//! Workspaces and elapsed-time hints. None of this state authorizes disclosure.
use super::*;
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum View {
    #[default]
    Home,
    Case,
}
impl View {
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Home => "home",
            Self::Case => "case",
        }
    }
    fn heading(self) -> &'static str {
        match self {
            Self::Home => "home-heading",
            Self::Case => "case-title",
        }
    }
    fn parse(value: &str) -> Option<Self> {
        Some(match value {
            "home" => Self::Home,
            "case" => Self::Case,
            _ => return None,
        })
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Support {
    Wallet,
    Stake,
    Recovery,
    Records,
}
impl Support {
    fn panel(self) -> &'static str {
        match self {
            Self::Wallet => "source-section",
            Self::Stake => "stake-section",
            Self::Recovery => "vote-storage",
            Self::Records => "records-section",
        }
    }
    fn heading(self) -> &'static str {
        match self {
            Self::Wallet => "source-heading",
            Self::Stake => "stake-heading",
            Self::Recovery => "recovery-heading",
            Self::Records => "records-heading",
        }
    }
    fn parse(value: &str) -> Option<Self> {
        Some(match value {
            "source" => Self::Wallet,
            "stake" => Self::Stake,
            "recovery" => Self::Recovery,
            "records" => Self::Records,
            _ => return None,
        })
    }
}
#[derive(Default)]
pub(super) struct State {
    pub view: View,
    pub support: Option<Support>,
    pub maintenance: bool,
    pub restore_backup: bool,
    pub recovery_needs_unlock: bool,
    pub reviewed: bool,
    pub focus_return: Option<String>,
    pub revision: u64,
    pub interaction: Rc<std::cell::Cell<u64>>,
    pub pointer_down: Rc<std::cell::Cell<bool>>,
    pub key_down: Rc<std::cell::Cell<bool>>,
    pub observed_at: Option<f64>,
    pub returned: bool,
    pub follow_case: Option<Uint256>,
    pub operation: Option<String>,
    pub operation_case: Option<Uint256>,
    pub return_to_vote: Option<Uint256>,
}
pub(super) fn hidden(id: &str, yes: bool) {
    if yes {
        let _ = element(id).set_attribute("hidden", "");
    } else {
        let _ = element(id).remove_attribute("hidden");
    }
}
pub(super) fn focus(id: &str) {
    let e = element(id);
    if e.tag_name() == "DETAILS" {
        let _ = e.set_attribute("open", "");
    }
    let mut parent = e.parent_element();
    let mut immediate = true;
    while let Some(node) = parent {
        if node.tag_name() == "DETAILS" && !(immediate && e.tag_name() == "SUMMARY") {
            let _ = node.set_attribute("open", "");
        }
        parent = node.parent_element();
        immediate = false;
    }
    // Native controls keep their normal Tab position after receiving focus.
    // Headings and status text need a programmatic target only.
    if !e
        .matches("a[href], button, input, select, textarea, summary, [tabindex], [contenteditable]:not([contenteditable=\"false\"])")
        .unwrap_or(false)
    {
        let _ = e.set_attribute("tabindex", "-1");
    }
    let _ = e.dyn_into::<web_sys::HtmlElement>().unwrap().focus();
}
pub(super) fn focus_current(app: &App) {
    focus(app.controls.journey.view.heading());
}
pub(super) fn show_notice(value: &str) {
    // Source callbacks may complete while another workspace is selected.
    // Their result remains owned by Source, rather than appearing in that task.
    text("notice-source", value);
}
pub(super) fn show(app: &Rc<RefCell<App>>, view: View, user: bool) {
    {
        let mut a = app.borrow_mut();
        if user {
            a.controls.pending_import = None;
        }
        if view != a.controls.journey.view && !a.busy {
            a.controls.pending = None;
            a.controls.journey.operation = None;
            hidden("action-review", true);
        }
        a.controls.journey.view = view;
        a.controls.journey.support = None;
        a.controls.journey.maintenance = false;
        a.controls.journey.return_to_vote = None;
        if user {
            a.controls.journey.revision = a.controls.journey.revision.wrapping_add(1);
        }
    }
    element("maintenance-dialog")
        .unchecked_into::<web_sys::HtmlDialogElement>()
        .close();
    if view == View::Home && user {
        if let Ok(history) = web_sys::window().unwrap().history() {
            let _ = history.push_state_with_url(&JsValue::NULL, "", Some("#home"));
        }
    }
    render(&app.borrow());
    super::presentation_state(&app.borrow());
    focus(view.heading());
    if view == View::Home {
        start_home(app);
    }
}
pub(super) fn open_support(app: &Rc<RefCell<App>>, support: Support) {
    {
        let mut a = app.borrow_mut();
        a.controls.pending_import = None;
        a.controls.journey.focus_return = if a.controls.journey.maintenance {
            Some("account-menu-summary".into())
        } else {
            document().active_element().map(|e| e.id())
        };
        a.controls.journey.support = Some(support);
        if a.controls.journey.maintenance || support != Support::Recovery {
            a.controls.journey.return_to_vote = None;
        }
        a.controls.journey.revision = a.controls.journey.revision.wrapping_add(1);
        if support == Support::Recovery
            && a.controls.journey.view == View::Case
            && !a.controls.journey.maintenance
        {
            a.controls.journey.return_to_vote =
                a.controls.selected.as_ref().map(|e| e.snapshot.case_id);
        }
    }
    render(&app.borrow());
    if app.borrow().controls.journey.maintenance {
        let dialog = element("maintenance-dialog").unchecked_into::<web_sys::HtmlDialogElement>();
        let _ = dialog.set_attribute("aria-labelledby", support.heading());
        if !dialog.open() {
            let _ = dialog.show_modal();
        }
    }
    focus(support.heading());
    if matches!(support, Support::Stake | Support::Records) && !app.borrow().wallet.connected {
        focus("connect");
    } else if support == Support::Stake && app.borrow().wallet.connected && !app.borrow().busy {
        dispatch(app.clone(), Command::ReadStake);
    }
}
pub(super) fn connected(app: &Rc<RefCell<App>>) {
    if app.borrow().busy || !app.borrow().wallet.connected {
        return;
    }
    let support = app.borrow().controls.journey.support;
    let current = app.borrow().controls.journey.view;
    if !app.borrow().controls.journey.maintenance && support == Some(Support::Wallet) {
        app.borrow_mut().controls.journey.support = None;
        render(&app.borrow());
    }
    if support == Some(Support::Stake) {
        dispatch(app.clone(), Command::ReadStake);
    } else if current == View::Home {
        refresh_work(app, true);
        dispatch(app.clone(), Command::ReadStake);
    } else if current == View::Case {
        if let Ok(id) = Uint256::decimal(&input("case-id").value()) {
            if id != Uint256::ZERO {
                dispatch(app.clone(), Command::Open(id));
            }
        }
    }
}
fn close_support(app: &Rc<RefCell<App>>) {
    let target = {
        let mut a = app.borrow_mut();
        a.controls.pending_import = None;
        a.controls.journey.support = None;
        a.controls.journey.maintenance = false;
        a.controls.journey.return_to_vote = None;
        a.controls.journey.revision = a.controls.journey.revision.wrapping_add(1);
        if !a.busy {
            a.controls.pending = None;
            a.controls.journey.operation = None;
            hidden("action-review", true);
        }
        a.controls.journey.focus_return.take()
    };
    element("maintenance-dialog")
        .unchecked_into::<web_sys::HtmlDialogElement>()
        .close();
    render(&app.borrow());
    if let Some(id) = target.filter(|id| {
        document()
            .get_element_by_id(id)
            .is_some_and(|e| e.closest("[hidden]").ok().flatten().is_none())
    }) {
        focus(&id);
    } else {
        focus_current(&app.borrow());
    }
}
fn support_panels(app: &App) {
    let j = &app.controls.journey;
    let host = element(if j.maintenance {
        "maintenance-body"
    } else if j.view == View::Case {
        "case-support"
    } else {
        "work-support"
    });
    for support in [
        Support::Wallet,
        Support::Stake,
        Support::Recovery,
        Support::Records,
    ] {
        let panel = element(support.panel());
        let active = (j.support == Some(support)
            && (support != Support::Stake || app.wallet.connected))
            || (!app.wallet.connected
                && support == Support::Wallet
                && matches!(j.support, Some(Support::Stake | Support::Records)));
        let destination = if active {
            host.clone()
        } else {
            element("support-store")
        };
        if panel
            .parent_element()
            .is_none_or(|p| p.id() != destination.id())
        {
            let _ = destination.append_child(&panel);
        }
        hidden(support.panel(), !active);
    }
    let close = element("close-task-support");
    if close.parent_element().is_none_or(|p| p.id() != host.id()) {
        let _ = host.append_child(&close);
    }
    hidden("close-task-support", j.support.is_none());
}
pub(super) fn now() -> Option<f64> {
    web_sys::window()?
        .performance()
        .map(|p| p.now())
        .filter(|n| n.is_finite())
}
pub(super) fn render(app: &App) {
    super::inline_image::render(app);
    let j = &app.controls.journey;
    // Home entry points keep the same position with or without a wallet.
    support_panels(app);
    hidden(
        "stale-case",
        j.view != View::Case || app.controls.selected.is_none() || app.controls.case_current,
    );
    text(
        "stale-case-note",
        if app.controls.case_needs_review {
            "The round or review material changed. Your previous review is retained. Refresh the current case to review the change before acting."
        } else {
            "Current case evidence is not verified. Refresh it before reviewing or acting; saved choices and acknowledgements are retained."
        },
    );
    hidden("review-acknowledgements", !app.controls.case_current);
    hidden("case-continue", true);
    disabled("case-continue", app.busy || app.controls.case_loading);
    hidden("cancel-case-read", !app.controls.case_loading);
    if app.controls.case_loading {
        text("case-note", "Loading authenticated case material…");
    }
    let needs_stake = app.wallet.connected
        && app
            .profile
            .as_ref()
            .is_some_and(|p| p.purpose.is_standard())
        && app
            .controls
            .moderator
            .as_ref()
            .is_some_and(|m| !m.moderator.staked);
    hidden("home-stake", !needs_stake);
    hidden("stake-actions", app.controls.moderator.is_none());
    if let Some(m) = &app.controls.moderator {
        text(
            "home-stake-note",
            &format!(
                "Stake {} to be considered for new voting opportunities. Stake can be frozen for missed reveals or losing votes; outstanding votes block withdrawal.",
                crate::browser::token_amounts::describe(
                    m.funds.stake_amount,
                    app.profile.as_ref().and_then(|p| p.display.as_ref())
                )
            ),
        );
    }
    text("lookup-source",&app.profile.as_ref().map(|p|format!("Looking in contract {}. Saved-work links select their original contract automatically.",p.deployment.moderation.address)).unwrap_or_default());
    hidden(
        "cancel-home-read",
        !app.controls.discovery_loading && !app.controls.work_loading,
    );
    hidden("load-cases", !app.controls.discovery_error);
    hidden("my-work", !app.controls.work_error);
    hidden(
        "next-cases",
        app.controls.next.is_none() || app.controls.discovery_loading,
    );
    let vote_backup = backup_is_vote_step(app);
    let restoring = j.support == Some(Support::Recovery) && j.restore_backup;
    hidden("vault-duty", restoring || j.maintenance);
    hidden(
        "backup-heading",
        restoring || (j.maintenance && j.support == Some(Support::Recovery)),
    );
    text(
        "backup-password-help",
        if app.vault.is_unlocked() {
            "Enter the backup's password, or leave empty to try the currently unlocked storage."
        } else {
            "Enter the password used to protect this backup."
        },
    );
    text("unlock-vault", "Continue with this password");
    let unlocking_new = j.view == View::Case
        && !j.maintenance
        && j.support == Some(Support::Recovery)
        && !j.restore_backup
        && !vote_backup;
    hidden("export-vault", restoring || unlocking_new);
    hidden("verify-backup", restoring || unlocking_new);
    text("verify-backup", "Check selected recovery file");
    hidden("import-backup", !restoring);
    hidden(
        "recovery-file-step",
        unlocking_new || (!restoring && !app.vault.is_unlocked()),
    );
    hidden(
        "vault-unlock-step",
        app.vault.is_unlocked() || (restoring && !j.recovery_needs_unlock),
    );
    hidden("use-backup-file", restoring || j.maintenance);
    text(
        "recovery-heading",
        if restoring {
            "Restore saved votes"
        } else if j.maintenance {
            "Back up my votes"
        } else {
            "Protect your private vote"
        },
    );
    if let Some(id) = j.return_to_vote.filter(|_| {
        app.controls.selected.as_ref().is_some_and(|e| {
            [1, 2].contains(&e.snapshot.vote.committee)
                && Uint256::hex(&e.snapshot.vote.commitment).is_ok_and(|v| v != Uint256::ZERO)
        })
    }) {
        text(
            "recovery-heading",
            &format!(
                "{} vote for Case {id}",
                if restoring { "Restore" } else { "Unlock" }
            ),
        );
    }
    text(
        "backup-heading",
        if vote_backup {
            "Save recovery before submitting"
        } else if restoring {
            "Restore a saved vote"
        } else {
            "Vote backups"
        },
    );
    text(
        "backup-instruction",
        if vote_backup {
            "Download your recovery file, then select the copy you saved. The app must open that saved copy and verify it contains this exact vote before submission. Downloading alone does not prove the file was saved correctly. Checking a file does not replace your decision."
        } else if restoring && j.return_to_vote.is_some() {
            "Choose your saved recovery file and its password. Existing votes are kept. Returning to Reveal requires a saved vote that exactly matches this case's on-chain commitment."
        } else if restoring {
            "Choose your saved recovery file and its password. Existing votes are kept."
        } else {
            "Save the encrypted file, then select the saved copy to check it. Keep its password until every included vote is settled."
        },
    );
    if j.view != View::Case {
        let backup = element("backup-controls");
        if backup
            .parent_element()
            .is_none_or(|p| p.id() != "backup-home")
        {
            let _ = element("backup-home").append_child(&backup);
        }
        hidden("backup-controls", false);
    }
    let _ = element("moderator-skip").set_attribute("href", &format!("#{}", j.view.heading()));
    let nodes = element("app").query_selector_all("[data-view]").unwrap();
    for i in 0..nodes.length() {
        if let Some(node) = nodes
            .item(i)
            .and_then(|n| n.dyn_into::<web_sys::Element>().ok())
        {
            if node.get_attribute("data-view").as_deref() == Some(j.view.name()) {
                let _ = node.remove_attribute("hidden");
            } else {
                let _ = node.set_attribute("hidden", "");
            }
        }
    }
    let nodes = element("app")
        .query_selector_all("[data-view-link]")
        .unwrap();
    for i in 0..nodes.length() {
        if let Some(node) = nodes
            .item(i)
            .and_then(|n| n.dyn_into::<web_sys::Element>().ok())
        {
            if node.get_attribute("data-view-link").as_deref() == Some(j.view.name()) {
                let _ = node.set_attribute("aria-current", "page");
            } else {
                let _ = node.remove_attribute("aria-current");
            }
        }
    }
    hidden("notice", true);
    text(
        "activity",
        if app.busy {
            "An action is in progress. Its controls stay locked until it finishes; leaving the page does not cancel a wallet request."
        } else {
            ""
        },
    );
    hidden("activity", !app.busy);
    text("pending-context", j.operation.as_deref().unwrap_or(""));
    hidden("pending-context", j.operation.is_none() || !app.busy);
    text(
        "moderator-context",
        &app.profile
            .as_ref()
            .map(|p| {
                if !app.wallet.connected {
                    return if p.purpose.is_standard() {
                        "Chiado testnet · Wallet not connected"
                    } else {
                        "Earlier official work · Wallet not connected"
                    }
                    .into();
                }
                format!(
                    "Chain {} · Deployment {}…{} · Account {}",
                    p.deployment.chain_id,
                    &p.deployment.moderation.address[..8],
                    &p.deployment.moderation.address[38..],
                    app.wallet
                        .account
                        .as_ref()
                        .filter(|_| app.wallet.connected)
                        .map(|a| format!("{}…{}", &a[..8], &a[a.len() - 6..]))
                        .unwrap_or_else(|| "not connected".into())
                )
            })
            .unwrap_or_else(|| "Account not connected".into()),
    );
    hidden(
        "work-setup",
        app.wallet.connected
            || j.view == View::Home
                && j.support == Some(Support::Recovery)
                && j.restore_backup
                && !j.maintenance,
    );
    hidden("work-connected", !app.wallet.connected);
    let tx = app
        .controls
        .last_transaction
        .as_ref()
        .filter(|tx| tx.hash.eq_ignore_ascii_case(&input("receipt-hash").value()));
    hidden(
        "receipt-return-stake",
        !tx.is_some_and(|tx| {
            tx.stake
                && app.profile.as_ref().is_some_and(|p| {
                    p.deployment.moderation.address == tx.profile.deployment.moderation.address
                })
        }),
    );
    let same_deployment = tx.is_some_and(|tx| {
        app.profile.as_ref().is_some_and(|p| {
            p.deployment.chain_id == tx.profile.deployment.chain_id
                && p.deployment
                    .moderation
                    .address
                    .eq_ignore_ascii_case(&tx.profile.deployment.moderation.address)
        })
    });
    hidden(
        "receipt-return-case",
        !same_deployment
            || tx.is_none_or(|tx| tx.stake || tx.case_id.is_none())
            || !app.wallet.connected,
    );
    let last = app.controls.last_transaction.as_ref().filter(|tx| {
        !tx.stake
            && app.wallet.connected
            && app
                .wallet
                .account
                .as_ref()
                .is_some_and(|v| v.eq_ignore_ascii_case(&tx.voter))
            && tx.case_id.is_some()
            && app.profile.as_ref().is_some_and(|p| {
                p.deployment.chain_id == tx.profile.deployment.chain_id
                    && p.deployment
                        .moderation
                        .address
                        .eq_ignore_ascii_case(&tx.profile.deployment.moderation.address)
            })
            && app
                .controls
                .selected
                .as_ref()
                .is_none_or(|e| Some(e.snapshot.case_id) == tx.case_id)
    });
    hidden("case-send-status", last.is_none());
    if let Some(tx) = last {
        let rows = crate::moderator::requests::load(&tx.profile, &tx.voter).ok();
        let record = rows.as_ref().and_then(|rs| {
            rs.iter().find(|r| {
                (r.hash.as_deref() == Some(tx.hash.as_str())
                    || r.resolved_hash.as_deref() == Some(tx.hash.as_str()))
                    && r.case_id.as_deref() == tx.case_id.map(|id| id.to_decimal()).as_deref()
            })
        });
        let label = match record.map(|r| r.action.as_str()) {
            Some("reveal") => "Reveal",
            Some("commit") => "Commit request",
            _ => "Transaction",
        };
        let state = match record
            .filter(|r| r.settled)
            .and_then(|r| r.resolved_outcome())
        {
            Some("confirmed") => "confirmed",
            Some("reverted") => "reverted",
            Some("cancelled") => "cancelled",
            _ if tx.hash.is_empty() => "result uncertain",
            _ => "submitted · awaiting confirmation",
        };
        text(
            "case-send-summary",
            &format!(
                "{label} {state}. Account {}. Refresh the case after checking the receipt.",
                tx.voter
            ),
        );
    }
    let e = app.controls.selected.as_ref();
    // Keep existing receipt recovery beside the current duty, including after reload.
    // Home and case-loading states retain their original feedback locations.
    for (id, fallback) in [
        ("unfinished-request", "pending-context"),
        ("case-send-status", "case-empty"),
    ] {
        let anchor = element(if j.view == View::Case && e.is_some() {
            "reveal-result"
        } else {
            fallback
        });
        let host = anchor.parent_element().unwrap();
        let panel = element(id);
        if panel.parent_element().is_none_or(|p| p != host) {
            let _ = host.insert_before(&panel, Some(&anchor));
        }
    }
    hidden(
        "resume-selected-case",
        j.view == View::Case
            || e.is_none()
                && app.controls.reading.is_none()
                && j.follow_case.is_none()
                && app.controls.resume.is_none(),
    );
    text(
        "resume-selected-case",
        &e.map(|e| format!("Resume Case {}", e.snapshot.case_id))
            .or_else(|| j.follow_case.map(|id| format!("Resume Case {id}")))
            .or_else(|| {
                app.controls
                    .resume
                    .as_ref()
                    .map(|r| format!("Resume Case {}", r.id))
            })
            .unwrap_or_default(),
    );
    hidden("operator-section", e.is_none());
    hidden("challenge-section", e.is_none());
    hidden("case-content", e.is_none());
    hidden(
        "case-empty",
        e.is_some()
            || app.controls.reading.is_some()
            || last.is_some()
            || app.controls.case_loading
            || j.follow_case.is_some(),
    );
    hidden(
        "resume-case",
        j.follow_case.is_none()
            || app.controls.case_loading
            || e.is_some()
            || app
                .controls
                .reading
                .as_ref()
                .is_some_and(|r| r.review.is_some()),
    );
    text(
        "resume-case",
        if app.wallet.connected {
            "Refresh this case"
        } else {
            "Retry lookup"
        },
    );
    text(
        "case-back",
        if e.is_none() && app.controls.reading.is_none() && j.follow_case.is_some() {
            "Back to lookup"
        } else {
            "Back to Home"
        },
    );
    text(
        "case-title",
        &e.map(|e| {
            app.controls
                .reading
                .as_ref()
                .and_then(|r| r.review.as_ref())
                .and_then(|r| r.metadata.as_ref())
                .map(|m| format!("{} · Case {}", m.title, e.snapshot.case_id))
                .unwrap_or_else(|| format!("Case {}", e.snapshot.case_id))
        })
        .or_else(|| {
            j.follow_case.map(|id| {
                if app.controls.case_loading {
                    format!("Looking up case {id}")
                } else {
                    format!("Case {id}")
                }
            })
        })
        .unwrap_or_else(|| "Case workspace".into()),
    );
    removal_status(app, e);
    if e.is_none() && app.controls.reading.is_some() {
        public_case(app);
        return;
    }
    if let Some(e) = e {
        let s = &e.snapshot;
        outcome(&s.case, s.source.number, app.controls.case_current);
        text(
            "case-identity",
            &format!(
                "Case {} · {}",
                s.case_id,
                app.profile.as_ref().unwrap().deployment.moderation.address
            ),
        );
        text(
            "case-topics",
            &app.controls
                .reading
                .as_ref()
                .and_then(|r| r.review.as_ref())
                .and_then(|r| r.metadata.as_ref())
                .map(|m| format!("Topics: {}", m.topics.join(" · ")))
                .unwrap_or_else(|| {
                    if app.controls.review_loading {
                        "Description and topic names are loading separately."
                    } else {
                        "See Content and review documents for the publication material."
                    }
                    .into()
                }),
        );
        let actions = case_actions(s, e.eligibility);
        hidden(
            "load-review",
            !app.controls.case_current
                || app
                    .controls
                    .review
                    .as_ref()
                    .is_some_and(|r| r.metadata_valid && r.guidelines_valid),
        );
        text("load-review", "Read the case materials");
        text(
            "close-a",
            if initial_a_below_floor(s) {
                if s.case.commits_a == 0 {
                    "Complete unresolved case"
                } else {
                    "Open reveal for existing voters"
                }
            } else {
                "Close first committee"
            },
        );
        hidden(
            "challenge-section",
            !app.controls.case_current || !actions.allowed(Action::Challenge),
        );
        hidden("challenge-limit", e.challenge_bound);
        text(
            "challenge",
            &if [1, 2].contains(&s.case.preliminary) {
                format!(
                    "Challenge: {}",
                    view::choice(
                        s.case.action_type,
                        if s.case.preliminary == 1 { 2 } else { 1 }
                    )
                )
            } else {
                "Challenge outcome".into()
            },
        );
        text("challenge-timing", &format!("Challenge deadline: {}. Your wallet must confirm the public opposing vote and its network fee.", moment(s.case.phase_deadline)));
        let recorded = Uint256::hex(&s.vote.commitment).is_ok_and(|n| n != Uint256::ZERO);
        hidden(
            "review-acknowledgements",
            !app.controls.case_current || recorded || ![1, 2].contains(&s.case.phase),
        );
        let documents = element("review-documents");
        let review_host = element(if recorded {
            "review-reference-slot"
        } else {
            "review-first-slot"
        });
        if documents
            .parent_element()
            .is_none_or(|p| p.id() != review_host.id())
        {
            let _ = review_host.append_child(&documents);
        }
        text(
            "unlock-saved-vote",
            if recorded {
                "Unlock or restore your vote"
            } else {
                "Unlock private vote storage"
            },
        );
        text("case-question", &view::question(&s.case));
        text(
            "case-state",
            &if app.controls.case_current {
                view::phase_label(s).to_owned()
            } else {
                format!("Last verified: {}", view::phase_label(s))
            },
        );
        let timing = if s.case.phase == 3 && s.outcome_recovery.as_ref().is_some_and(|r| r.cached())
        {
            format!(
                "Original hash saved · no draw expiry · observed block {}",
                s.source.number
            )
        } else if view::draw_window(s) != view::DrawWindow::Unarmed {
            format!(
                "Draw blocks {}–{} · observed {}",
                s.case.outcome_seed_block.saturating_add(1),
                s.outcome_recovery
                    .as_ref()
                    .map_or(s.case.outcome_seed_block.saturating_add(250), |r| r
                        .recover_until),
                s.source.number
            )
        } else if s.case.phase == 3 {
            format!(
                "Confirmed reveal deadline: {} (verified at block {}). Missing it can freeze your stake.",
                moment(s.case.phase_deadline),
                s.source.number
            )
        } else {
            view::deadline(s)
                .map(|(label, n)| format!("{label}: {} (at this read)", moment(n)))
                .unwrap_or_else(|| "No current phase deadline.".into())
        };
        text(
            "case-timing",
            if s.case.phase == 3 && s.case.outcome_seed_block != 0 {
                "Waiting for review completion. No new vote is needed."
            } else {
                &timing
            },
        );
        if recorded && s.vote.revealed == 0 && [1, 2].contains(&s.case.phase) {
            if !s.initial_committee_floor.known() {
                text(
                    "case-timing",
                    "Voting timing is not currently verified. Keep your saved vote; this page will retry the read.",
                );
            } else if let Some(schedule) = &e.reveal_schedule {
                if s.case.phase == 2 && s.case.commits_b >= 3 {
                    text(
                        "case-timing",
                        &format!(
                            "Reveal opens {}. Its deadline is fixed at {}. Missing it can freeze your stake.",
                            moment(schedule.opens_at),
                            moment(schedule.deadline)
                        ),
                    );
                } else {
                    // Version-1 schedules use a fixed 15-minute third-vote window.
                    let earliest = if s.case.phase == 1 {
                        let a_close = if s.case.commits_a >= 3 {
                            s.schedule.deadline_a
                        } else {
                            s.schedule
                                .deadline_a
                                .min(s.source.timestamp.saturating_add(900))
                        };
                        let via_b = a_close.saturating_add(900).min(schedule.opens_at);
                        if s.case.challenges == 0
                            && s.initial_committee_floor.minimum().is_some_and(|floor| {
                                Uint256::from_u64(s.case.commits_a.into()) < floor
                            })
                        {
                            via_b.min(s.schedule.deadline_a)
                        } else {
                            via_b
                        }
                    } else {
                        s.source
                            .timestamp
                            .saturating_add(900)
                            .min(schedule.opens_at)
                    };
                    text(
                        "case-timing",
                        &format!(
                            "Check back by {}: reveal may open from then as voting finishes. Once it opens, you have {} to reveal; missing it can freeze your stake. This page watches for changes while open.",
                            moment(earliest),
                            view::duration(schedule.deadline.saturating_sub(schedule.opens_at))
                        ),
                    );
                }
            } else if !initial_a_below_floor(s) {
                text(
                    "case-timing",
                    &format!(
                        "Vote recorded. Current voting deadline: {}. Reveal timing is not yet verified; this page checks for updates. Older deployments can still need operator advancement.",
                        moment(
                            if s.case.phase == 1
                                && s.initial_committee_floor.minimum().is_some_and(|floor| {
                                    Uint256::from_u64(s.case.commits_a.into()) < floor
                                })
                            {
                                s.schedule.deadline_a
                            } else {
                                s.schedule.deadline_b
                            }
                        )
                    ),
                );
            }
        }
        let selection =
            view::eligibility_guidance(s, e.eligibility_schedule.as_ref(), e.stake_established);
        text("eligibility-timing", selection.as_deref().unwrap_or(""));
        hidden("eligibility-timing", selection.is_none());
        let draw_note = view::draw_phase_note(s);
        text("draw-phase-note", draw_note.as_deref().unwrap_or(""));
        hidden("draw-guidance", draw_note.is_none());
        hidden(
            "draw-progress-link",
            view::draw_window(s) != view::DrawWindow::Open,
        );
        let participation = view::participation_block(s, e.eligibility);
        // Avoid an irrelevant unlock prompt, but retain a matching saved choice.
        // Recorded votes return no participation block and retain this panel too.
        hidden(
            "saved-vote-section",
            (participation.is_some()
                || s.case.phase == 4 && !recorded
                || s.case.phase == 3 && s.case.outcome_seed_block != 0 && !recorded
                || recorded && s.vote.committee == 0)
                && local_record(app, e).is_err(),
        );
        let stake_route = matches!(
            participation,
            Some(view::ParticipationBlock::InactiveStake | view::ParticipationBlock::FrozenStake)
        );
        hidden(
            "participation-links",
            participation.is_none() || !app.controls.case_current,
        );
        hidden("participation-stake", !stake_route);
        hidden("participation-browse", stake_route);
        let prepare = app.controls.case_current && !recorded && actions.allowed(Action::Commit);
        let host = element(
            if j.view == View::Case && prepare && j.support != Some(Support::Recovery) {
                "commit-backup-slot"
            } else {
                "backup-home"
            },
        );
        let backup = element("backup-controls");
        if backup.parent_element().is_none_or(|p| p.id() != host.id()) {
            let _ = host.append_child(&backup);
        }
        hidden(
            "operator-route",
            ![
                Action::CloseCommitA,
                Action::CloseCommitB,
                Action::CloseReveal,
                Action::Draw,
                Action::CacheOutcome,
                Action::ExpireOutcome,
                Action::CloseChallenge,
                Action::WithdrawRefund,
            ]
            .iter()
            .any(|action| actions.allowed(*action)),
        );
        let saved = local_record(app, e);
        hidden(
            "reveal-result",
            !recorded || ![1, 2].contains(&s.vote.committee),
        );
        hidden(
            "backup-controls",
            j.view == View::Case
                && j.support != Some(Support::Recovery)
                && (saved.is_err() || !app.vault.is_unlocked()),
        );
        let editing = app.controls.changing.as_ref().is_some_and(|old| {
            saved.as_ref().is_ok_and(|v| v == old) && app.vault.can_correct(old)
        });
        let reviewed = j.reviewed && review_allowed(app, e, 2);
        hidden(
            "prepare-controls",
            !prepare || saved.is_ok() || !reviewed || !app.vault.is_unlocked(),
        );
        hidden("commit-controls", !prepare || saved.is_err() || editing);
        hidden("saved-vote-section", saved.is_err());
        if !recorded && (1..=2).contains(&s.case.phase) && saved.is_err() {
            hidden("case-continue", false);
            text(
                "case-continue",
                if !s.moderator.staked {
                    "Prepare my stake"
                } else if !reviewed {
                    "Continue after reviewing"
                } else if !app.vault.is_unlocked() {
                    "Protect my private vote"
                } else {
                    "Choose your decision below"
                },
            );
            if reviewed && app.vault.is_unlocked() && prepare {
                hidden("case-continue", true);
            }
            if s.moderator.staked && !prepare {
                hidden("case-continue", true);
            }
        }
        hidden(
            "reveal-controls",
            !app.controls.case_current
                || !view::can_return_to_reveal(s)
                || !app.vault.is_unlocked()
                || saved.is_err(),
        );
        hidden(
            "settlement-controls",
            !recorded || ![4, 5, 6].contains(&s.case.phase),
        );
        text(
            "claim",
            if s.case.phase == 5 && s.vote.revealed != 0 && s.vote.revealed == s.case.preliminary {
                "Claim reward and settle vote"
            } else {
                "Settle vote"
            },
        );
        for (id, action) in ACTIONS {
            if *action != Action::Challenge {
                hidden(id, !actions.allowed(*action));
            }
        }
        hidden(
            "progress-controls",
            ![
                Action::CloseCommitA,
                Action::CloseCommitB,
                Action::CloseReveal,
                Action::Draw,
                Action::CacheOutcome,
                Action::ExpireOutcome,
                Action::CloseChallenge,
                Action::WithdrawRefund,
            ]
            .iter()
            .any(|a| actions.allowed(*a))
                && view::draw_window(s) == view::DrawWindow::Unarmed,
        );
        hidden(
            "unlock-saved-vote",
            !(app.controls.case_current
                && view::can_return_to_reveal(s)
                && (!app.vault.is_unlocked() || local_record(app, e).is_err())),
        );
        text(
            "unlock-saved-vote",
            if app.vault.is_unlocked() || app.vault.has_saved_data() == Ok(false) {
                "Restore saved vote"
            } else {
                "Unlock saved vote"
            },
        );
        // Choice preparation is local. Corrections retain earlier encrypted secrets.
        text(
            "commit-duty",
            if recorded {
                view::own_duty(s, e.eligibility)
            } else {
                "You will need to return and reveal this vote. Missing the reveal can freeze your stake."
            },
        );
        text(
            "operator-refund-summary",
            &if s.refund_owed != Uint256::ZERO {
                format!(
                    "Refund: {} to original submitter {}. Anyone can trigger withdrawal; the contract always pays that original submitter address.",
                    crate::browser::token_amounts::describe(
                        s.refund_owed,
                        app.profile.as_ref().and_then(|p| p.display.as_ref())
                    ),
                    s.case.submitter
                )
            } else {
                "Check the receipt, then refresh the case to confirm settlement.".into()
            },
        );

        text(
            "settlement-summary",
            &if app.controls.case_current {
                view::settlement_summary(s)
            } else {
                format!(
                    "Previous evidence only: {} Refresh the case before acting.",
                    view::settlement_summary(s)
                )
            },
        );
        if [5, 6].contains(&s.case.phase) {
            text(
                "next-step",
                &if app.controls.case_current {
                    view::settlement_summary(s)
                } else {
                    "Current settlement evidence is unavailable. Refresh this case; saved records are retained.".into()
                },
            );
        }
        if app.controls.case_current && s.vote.settled {
            for id in [
                "saved-vote-section",
                "commit-controls",
                "reveal-controls",
                "unlock-saved-vote",
                "reveal-result",
                "participation-links",
            ] {
                hidden(id, true);
            }
            if j.support != Some(Support::Recovery) && !j.maintenance {
                hidden("backup-controls", true);
            }
            text("settlement-heading", "Your vote is settled");
        } else {
            text(
                "settlement-heading",
                if s.case.phase == 4 {
                    "Your vote · awaiting final outcome"
                } else {
                    "Your vote and settlement"
                },
            );
        }

        if !app.controls.case_current {
            hidden("progress-controls", true);
            text(
                "case-timing",
                &view::deadline(s)
                    .map(|(label, at)| {
                        format!(
                            "Last observed {label}: {}. Current state is unverified.",
                            moment(at)
                        )
                    })
                    .unwrap_or_else(|| {
                        "Previous state is historical; current timing is unverified.".into()
                    }),
            );
            text(
                "next-step",
                "Fresh case evidence is unavailable. Refresh before continuing; your reviewed documents and saved recovery are retained.",
            );
        }
        elapsed(app);
    } else {
        text("evidence-age", "");
        text("return-note", "");
    }
}
fn removal_status(app: &App, evidence: Option<&CaseEvidence>) {
    let Some(e) = evidence.filter(|e| e.snapshot.case.action_type == 1) else {
        hidden("removal-review", true);
        for id in [
            "removal-origin",
            "removal-membership",
            "removal-topics",
            "removal-note",
        ] {
            text(id, "");
        }
        return;
    };
    hidden("removal-review", false);
    let c = &e.snapshot.case;
    let target = e
        .target_moderation
        .as_deref()
        .or_else(|| {
            app.profile
                .as_ref()
                .map(|p| p.deployment.moderation.address.as_str())
        })
        .unwrap_or("Unknown source");
    text(
        "removal-origin",
        &format!("Target approval: Case {} at {target}", c.target_case_id),
    );
    let decision = match (c.phase, c.preliminary) {
        (5, 1) => "Removal approved.",
        (5, 2) => "Removal rejected.",
        (6, _) => "Unresolved removal.",
        _ => "Removal review is still open.",
    };
    text("removal-decision", decision);
    let result = if !app.controls.case_current {
        text(
            "removal-membership",
            "Previous listing evidence is no longer current. Refresh listing status.",
        );
        None
    } else {
        match &e.removal_status {
            Some(Ok(rows)) => Some(rows),
            Some(Err(_)) => {
                text(
                    "removal-membership",
                    "Current topic ownership could not be checked. This does not cancel the case or a recorded vote.",
                );
                None
            }
            None => {
                text(
                    "removal-membership",
                    if e.target_moderation.is_some() {
                        "Current topic ownership has not been checked. Load review documents or refresh listing status."
                    } else {
                        "This source does not expose approval ownership. Existing case and vote actions remain available."
                    },
                );
                None
            }
        }
    };
    if let Some(rows) = result {
        let owned = rows
            .iter()
            .filter(|r| {
                r.origin.as_ref().is_some_and(|o| {
                    o.moderation.eq_ignore_ascii_case(target) && o.case_id == c.target_case_id
                })
            })
            .count();
        let absent = rows.iter().filter(|r| r.origin.is_none()).count();
        let other = rows.len() - owned - absent;
        text(
            "removal-membership",
            &format!(
                "Current topics: {owned} under the target approval; {other} under other approvals; {absent} not listed. Checked at block {}, {}.",
                e.snapshot.source.number,
                moment(e.snapshot.source.timestamp)
            ),
        );
        let details = rows
            .iter()
            .enumerate()
            .map(|(i, r)| {
                let status = match &r.origin {
                    None => "Not listed".into(),
                    Some(o)
                        if o.moderation.eq_ignore_ascii_case(target)
                            && o.case_id == c.target_case_id =>
                    {
                        "Listed under the target approval".into()
                    }
                    Some(o) => format!(
                        "Listed under another approval: {} / Case {}",
                        o.moderation, o.case_id
                    ),
                };
                format!("Topic {}: {status}\n{}", i + 1, r.key)
            })
            .collect::<Vec<_>>()
            .join("\n\n");
        text(
            "removal-topics",
            &format!("{details}\n\nSource block hash: {}", e.snapshot.source.hash),
        );
    } else {
        text(
            "removal-topics",
            &e.removal_status
                .as_ref()
                .and_then(|r| r.as_ref().err())
                .map(|code| format!("Details: {code}"))
                .unwrap_or_else(|| "No current ownership evidence.".into()),
        );
    }
}

pub(super) fn elapsed(app: &App) {
    let wall = js_sys::Date::now() / 1000.0;
    if wall.is_finite() && wall >= 0.0 {
        for (id, result) in &app.controls.work {
            if let Ok(e) = result {
                if case_actions(&e.snapshot, e.eligibility).allowed(Action::Reveal) {
                    if let Some(node) =
                        document().get_element_by_id(&format!("work-time-{}", id.key()))
                    {
                        let left = e.snapshot.case.phase_deadline.saturating_sub(wall as u64);
                        node.set_text_content(Some(&format!("Reveal deadline: {}. {} min remaining (device estimate). Open the case for current availability.", moment(e.snapshot.case.phase_deadline), left.div_ceil(60))));
                    }
                }
            }
        }
    }
    let j = &app.controls.journey;
    let Some(e) = app.controls.selected.as_ref() else {
        return;
    };
    let elapsed = j
        .observed_at
        .zip(now())
        .map(|(then, now)| ((now - then).max(0.0) / 1000.0) as u64);
    let age = elapsed
        .map(|n| {
            format!(
                "Last verified {} ago. Checking automatically while this page is open (block {}).",
                format!("{} min {} sec", n / 60, n % 60),
                e.snapshot.source.number
            )
        })
        .unwrap_or_else(|| "Elapsed time unavailable. Refresh case evidence.".into());
    text("evidence-age", &age);
    text(
        "return-note",
        if j.returned {
            "Checking for changes since you left. Your saved choice and recovery are retained."
        } else {
            ""
        },
    );
    hidden("return-note", !j.returned);
    if app.controls.case_current && e.snapshot.vote.revealed != 0 && !app.busy {
        text(
            "reveal-result",
            "Reveal confirmed in the verified case state. No further reveal is needed.",
        );
    }
    if app.controls.case_current && case_actions(&e.snapshot, e.eligibility).allowed(Action::Reveal)
    {
        let pending = match (&app.profile, &app.wallet.account) {
            (Some(p), Some(v)) => crate::moderator::requests::summary(p, v).unwrap_or_else(|_| {
                Some("Saved requests cannot be checked. Sending remains blocked.".into())
            }),
            _ => None,
        };
        let wall = js_sys::Date::now() / 1000.0;
        if wall.is_finite() && wall >= 0.0 {
            let remaining = e.snapshot.case.phase_deadline.saturating_sub(wall as u64);
            text(
                "next-step",
                &if app.busy || app.controls.pending.is_some() {
                    "Your current action is in progress. Follow its confirmation below; do not send again.".into()
                } else if pending.is_some() {
                    "A saved transaction remains unresolved. Check its outcome before another reveal.".into()
                } else if remaining == 0 {
                    "The countdown has ended. Checking the chain for current availability.".into()
                } else {
                    format!(
                        "Your reveal is due in {} min (device-time estimate). {}",
                        remaining.div_ceil(60),
                        if !app.vault.is_unlocked() {
                            "Unlock your saved vote to continue."
                        } else if local_record(app, e).is_err() {
                            "Restore your saved vote to continue."
                        } else {
                            "Reveal your saved vote before the deadline."
                        }
                    )
                },
            );
        }
    }
    // This display estimate never grants reveal readiness; the source evidence and
    // both disclosure guards remain authoritative.

    // Source deadlines and the repeated disclosure guards remain authoritative.
}
fn card_text(parent: &web_sys::Element, tag: &str, class: &str, value: &str) {
    let node = document().create_element(tag).unwrap();
    node.set_class_name(class);
    node.set_text_content(Some(value));
    parent.append_child(&node).unwrap();
}
fn card_heading(parent: &web_sys::Element, id: Uint256, evidence: Option<&CaseEvidence>) {
    let row = document().create_element("div").unwrap();
    row.set_class_name("card-heading");
    card_text(&row, "h3", "", &format!("Case {id}"));
    let phase = evidence
        .map(|e| view::phase_label(&e.snapshot))
        .unwrap_or("Evidence unavailable");
    card_text(&row, "span", "badge", phase);
    parent.append_child(&row).unwrap();
}

pub(super) fn work_rows(app: &App) -> Result<()> {
    let mut rows = app.controls.work.iter().collect::<Vec<_>>();
    rows.sort_by_key(|(key, result)| {
        (
            result
                .as_ref()
                .map(|e| view::work_order(&e.snapshot, e.eligibility))
                .unwrap_or((1, 0)),
            key.key(),
        )
    });
    let active = element("work-list");
    let completed = element("completed-list");
    active.set_text_content(None);
    completed.set_text_content(None);
    let current = crate::browser::official::current()?;
    for (key, result) in rows {
        let card = document()
            .create_element("article")
            .map_err(|_| "DOM_UNAVAILABLE")?;
        card.set_class_name("work-card");
        card.set_id(&format!("work-card-{}", key.key()));
        card_heading(&card, key.id, result.as_ref().ok());
        let settled = result.as_ref().is_ok_and(|e| e.snapshot.vote.settled);
        if key.profile.deployment.moderation.address != current.deployment.moderation.address {
            card_text(
                &card,
                "p",
                "hint",
                "Earlier saved work · its original contract will be selected automatically.",
            );
        }
        match result {
            Ok(e) => {
                card_text(
                    &card,
                    "p",
                    "card-summary",
                    &view::question(&e.snapshot.case),
                );
                card_text(
                    &card,
                    "p",
                    "hint",
                    view::own_duty(&e.snapshot, e.eligibility),
                );
                let timing = view::deadline(&e.snapshot)
                    .map(|(label, at)| format!("{label}: {}", moment(at)))
                    .unwrap_or_default();
                card_text(&card, "p", "meta", &timing);
                if let Some(node) = card.last_element_child() {
                    node.set_id(&format!("work-time-{}", key.key()));
                }
            }
            Err(code) => card_text(
                &card,
                "p",
                "callout error",
                &format!("Could not check this saved case. {}", view::error(code)),
            ),
        }
        let button = document().create_element("button").unwrap();
        button.set_attribute("type", "button").unwrap();
        button
            .set_attribute("data-work-case", &key.id.to_decimal())
            .unwrap();
        button
            .set_attribute(
                "data-case-contract",
                &key.profile.deployment.moderation.address,
            )
            .unwrap();
        button.set_text_content(Some(match result {
            Ok(_) if settled => "View completed vote",
            Ok(e) if case_actions(&e.snapshot, e.eligibility).allowed(Action::Reveal) => {
                "Continue to reveal"
            }
            Ok(e) if case_actions(&e.snapshot, e.eligibility).allowed(Action::Claim) => {
                "Open settlement"
            }
            Ok(e)
                if Uint256::hex(&e.snapshot.vote.commitment).is_ok_and(|v| v != Uint256::ZERO) =>
            {
                "View vote and timing"
            }
            Ok(_) => "Continue review",
            Err(_) => "Retry opening case",
        }));
        card.append_child(&button).unwrap();
        if settled {
            completed.append_child(&card).unwrap();
        } else {
            active.append_child(&card).unwrap();
        }
    }
    hidden("completed-work", completed.child_element_count() == 0);
    Ok(())
}
pub(super) fn browse_rows(cases: &[evidence::PublicCase]) {
    let root = element("browse-list");
    root.set_text_content(None);
    let profile = crate::browser::official::current().expect("official source");
    for e in cases {
        let card = document().create_element("article").unwrap();
        card.set_class_name("work-card");
        card_text(
            &card,
            "h3",
            "",
            &format!("Case {} · {}", e.id, view::question(&e.case)),
        );
        card_text(&card, "p", "hint", public_phase(e.case.phase));
        card_text(
            &card,
            "p",
            "hint",
            "Open to review. Your eligibility is checked only after connecting.",
        );
        let button = document().create_element("button").unwrap();
        button
            .set_attribute("data-work-case", &e.id.to_decimal())
            .unwrap();
        button
            .set_attribute("data-case-contract", &profile.deployment.moderation.address)
            .unwrap();
        button.set_text_content(Some("Review case"));
        button.set_attribute("data-primary", "true").unwrap();
        card.append_child(&button).unwrap();
        root.append_child(&card).unwrap();
    }
}
fn public_phase(phase: u8) -> &'static str {
    match phase {
        1 | 2 => "Voting review",
        3 => "Reveal stage",
        4 => "Outcome review",
        5 => "Review completed",
        6 => "Unresolved",
        _ => "Status unavailable",
    }
}
fn outcome(case: &CaseInfo, block: u64, current: bool) {
    let verdict = view::verdict(case);
    hidden("case-outcome", verdict.is_none());
    if let Some(verdict) = verdict {
        text(
            "case-outcome-title",
            &if current {
                verdict
            } else {
                format!("Last verified: {verdict}")
            },
        );
        let effect = if case.phase == 4 {
            "This is preliminary. It can still be challenged before the deadline."
        } else if case.phase == 6 {
            "No approval or removal decision was completed. Personal vote obligations must still be checked."
        } else if case.action_type == 1 {
            "This decision concerns the targeted approval. Current topic ownership is shown separately; newer approvals are not removed by this decision."
        } else {
            "This is the case's final publication decision. Current index membership is a separate fact."
        };
        text(
            "case-outcome-note",
            &format!("{effect} Verified at block {block}."),
        );
    }
}
fn public_case(app: &App) {
    let Some(r) = &app.controls.reading else {
        return;
    };
    hidden("case-content", false);
    outcome(&r.case.case, r.case.source.number, true);
    hidden("case-empty", true);
    hidden("review-acknowledgements", true);
    text(
        "case-title",
        &r.review
            .as_ref()
            .and_then(|v| v.metadata.as_ref())
            .map(|m| format!("{} · Case {}", m.title, r.case.id))
            .unwrap_or_else(|| format!("Case {}", r.case.id)),
    );
    text(
        "case-identity",
        &format!(
            "Case {} · {}",
            r.case.id, r.profile.deployment.moderation.address
        ),
    );
    text(
        "case-topics",
        &r.review
            .as_ref()
            .and_then(|v| v.metadata.as_ref())
            .map(|m| format!("Topics: {}", m.topics.join(" · ")))
            .unwrap_or_else(|| {
                if app.controls.review_loading {
                    "Description and topic names are loading separately."
                } else {
                    "Topic names could not be authenticated; retry the review material."
                }
                .into()
            }),
    );
    text("case-question", &view::question(&r.case.case));
    text("case-state", public_phase(r.case.case.phase));
    text(
        "case-timing",
        &format!(
            "Public evidence checked {}",
            moment(r.case.source.timestamp)
        ),
    );
    text(
        "next-step",
        if [5, 6].contains(&r.case.case.phase) {
            "Read the outcome above. Connect your account to check whether your vote still needs settlement."
        } else {
            "Read the case first. Connect when you want to participate; eligibility and stake will then be checked."
        },
    );
    for id in [
        "prepare-controls",
        "reveal-result",
        "commit-controls",
        "saved-vote-section",
        "reveal-controls",
        "settlement-controls",
        "challenge-section",
        "operator-section",
        "participation-links",
        "unlock-saved-vote",
    ] {
        hidden(id, true);
    }
    hidden("case-continue", false);
    text(
        "case-continue",
        if [5, 6].contains(&r.case.case.phase) {
            "Check my vote"
        } else {
            "Continue to participate"
        },
    );
    hidden("load-review", app.controls.review_loading);
    let docs = element("review-documents");
    let first = element("review-first-slot");
    if docs.parent_element().is_none_or(|p| p.id() != first.id()) {
        let _ = first.append_child(&docs);
    }
    let _ = docs.set_attribute("open", "");
    if let Some(review) = &r.review {
        text(
            "metadata-summary",
            &review
                .metadata
                .as_ref()
                .map(|m| m.title.clone())
                .unwrap_or_else(|| "Description could not be authenticated".into()),
        );
        text(
            "metadata",
            &review
                .metadata
                .as_ref()
                .map(view::metadata)
                .unwrap_or_else(|| "Description unavailable. Retry before deciding.".into()),
        );
        text(
            "guidelines",
            review
                .guidelines_text
                .as_deref()
                .unwrap_or("Guidelines could not be authenticated."),
        );
        hidden(
            "load-review",
            app.controls.review_loading
                || review.metadata.is_some() && review.guidelines_text.is_some(),
        );
        if let Ok(url) = evidence::content_url(&r.profile, &r.case.case.content_hash) {
            let _ = element("content-link").set_attribute("href", &url);
        }
    }
    if r.case.case.action_type == 1 {
        hidden("removal-review", false);
        text(
            "removal-origin",
            &format!(
                "Target approval: Case {} · {}",
                r.case.case.target_case_id,
                r.case
                    .target_moderation
                    .as_deref()
                    .unwrap_or(&r.profile.deployment.moderation.address)
            ),
        );
        text(
            "removal-decision",
            "The question is whether this approval's listings should be removed, not whether to delete its content.",
        );
        text(
            "removal-membership",
            "Current topic ownership will be checked before a connected account votes.",
        );
    }
}
pub(super) fn install(app: Rc<RefCell<App>>) {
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
            let a = app.borrow();
            let j = &a.controls.journey;
            (
                j.interaction.clone(),
                j.pointer_down.clone(),
                j.key_down.clone(),
            )
        };
        let interaction =
            Closure::<dyn FnMut(web_sys::Event)>::new(move |event: web_sys::Event| {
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
        document()
            .add_event_listener_with_callback_and_bool(
                event,
                interaction.as_ref().unchecked_ref(),
                true,
            )
            .unwrap();
        interaction.forget();
    }
    let (revision, pointer, key) = {
        let a = app.borrow();
        let j = &a.controls.journey;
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
        .add_event_listener_with_callback("blur", blur.as_ref().unchecked_ref())
        .unwrap();
    blur.forget();
    let returning = app.clone();
    let unlock = Closure::<dyn FnMut(web_sys::Event)>::new(move |event: web_sys::Event| {
        event.prevent_default();
        let id = returning
            .borrow()
            .controls
            .selected
            .as_ref()
            .map(|e| e.snapshot.case_id);
        returning.borrow_mut().controls.journey.return_to_vote = id;
        let restore = returning.borrow().vault.is_unlocked()
            || returning.borrow().vault.has_saved_data() == Ok(false);
        returning.borrow_mut().controls.journey.restore_backup = restore;
        returning.borrow_mut().controls.journey.maintenance = false;
        let field = if restore {
            "backup-file"
        } else {
            "vault-password"
        };
        open_support(&returning, Support::Recovery);
        focus(field);
    });
    element("unlock-saved-vote")
        .add_event_listener_with_callback("click", unlock.as_ref().unchecked_ref())
        .unwrap();
    unlock.forget();

    let copy = app.clone();
    let handler = Closure::<dyn FnMut(web_sys::Event)>::new(move |event: web_sys::Event| {
        let Some(target) = event
            .target()
            .and_then(|n| n.dyn_into::<web_sys::Element>().ok())
        else {
            return;
        };
        if target.id() == "resume-selected-case" {
            event.prevent_default();
            let saved = copy.borrow().controls.resume.clone();
            if let Some(saved) = saved {
                let _ = open_known(
                    &copy,
                    &saved.profile.deployment.moderation.address,
                    saved.id,
                );
            }
            return;
        }
        if let Some(link) = target.closest("[data-support-link]").ok().flatten() {
            if let Some(support) = link
                .get_attribute("data-support-link")
                .as_deref()
                .and_then(Support::parse)
            {
                event.prevent_default();
                copy.borrow_mut().controls.journey.maintenance =
                    link.has_attribute("data-maintenance");
                copy.borrow_mut().controls.journey.restore_backup =
                    link.get_attribute("data-recovery-mode").as_deref() == Some("restore");
                let _ = element("account-menu").remove_attribute("open");
                open_support(&copy, support);
            }
            return;
        }
        if target
            .closest("[data-operator-link]")
            .ok()
            .flatten()
            .is_some()
        {
            event.prevent_default();
            let _ = element("operator-section").set_attribute("open", "");
            focus("operator-heading");
            return;
        }
        let Some(link) = target.closest("[data-view-link]").ok().flatten() else {
            return;
        };
        let Some(view) = link
            .get_attribute("data-view-link")
            .as_deref()
            .and_then(View::parse)
        else {
            return;
        };
        event.prevent_default();
        show(&copy, view, true);
        if link.id() == "case-back"
            && copy.borrow().controls.selected.is_none()
            && copy.borrow().controls.reading.is_none()
        {
            focus("case-id");
        }
    });
    element("app")
        .add_event_listener_with_callback("click", handler.as_ref().unchecked_ref())
        .unwrap();
    handler.forget();
    let restore_file = app.clone();
    let use_file = Closure::<dyn FnMut()>::new(move || {
        restore_file.borrow_mut().controls.journey.restore_backup = true;
        render(&restore_file.borrow());
        focus("backup-file");
    });
    element("use-backup-file")
        .add_event_listener_with_callback("click", use_file.as_ref().unchecked_ref())
        .unwrap();
    use_file.forget();
    let continuing = app.clone();
    let next = Closure::<dyn FnMut()>::new(move || {
        if continuing.borrow().busy {
            return;
        }
        continuing.borrow_mut().controls.journey.maintenance = false;
        continuing.borrow_mut().controls.journey.restore_backup = false;
        if !continuing.borrow().wallet.connected {
            open_support(&continuing, Support::Wallet);
            return;
        }
        let evidence = {
            let a = continuing.borrow();
            selected(&a).cloned()
        };
        let e = match evidence {
            Ok(e) => e,
            Err(_) => {
                dispatch(continuing.clone(), Command::RefreshSelected);
                return;
            }
        };
        if !e.snapshot.moderator.staked {
            open_support(&continuing, Support::Stake);
            return;
        }
        if !review_allowed(&continuing.borrow(), &e, 2) {
            focus("review-documents");
            return;
        }
        continuing.borrow_mut().controls.journey.reviewed = true;
        let _ = element("review-documents").remove_attribute("open");
        if !continuing.borrow().vault.is_unlocked() {
            open_support(&continuing, Support::Recovery);
        } else {
            continuing.borrow_mut().controls.journey.support = None;
            render(&continuing.borrow());
            focus("decision-heading");
        }
    });
    element("case-continue")
        .add_event_listener_with_callback("click", next.as_ref().unchecked_ref())
        .unwrap();
    next.forget();
    let cancelling = app.clone();
    let cancel_read = Closure::<dyn FnMut()>::new(move || {
        let mut a = cancelling.borrow_mut();
        a.controls
            .case_epoch
            .set(a.controls.case_epoch.get().wrapping_add(1));
        a.controls.case_loading = false;
        drop(a);
        text(
            "case-note",
            if cancelling.borrow().controls.reading.is_some() {
                "Stopped loading review material. Verified case information is retained; retry when ready."
            } else {
                "Lookup canceled. Retry or return to change the case number."
            },
        );
        render(&cancelling.borrow());
    });
    element("cancel-case-read")
        .add_event_listener_with_callback("click", cancel_read.as_ref().unchecked_ref())
        .unwrap();
    cancel_read.forget();
    let closing = app.clone();
    let close = Closure::<dyn FnMut(web_sys::Event)>::new(move |_| {
        close_support(&closing);
    });
    element("close-task-support")
        .add_event_listener_with_callback("click", close.as_ref().unchecked_ref())
        .unwrap();
    element("dismiss-maintenance")
        .add_event_listener_with_callback("click", close.as_ref().unchecked_ref())
        .unwrap();
    close.forget();
    let closed = app.clone();
    let dialog_closed = Closure::<dyn FnMut()>::new(move || {
        if closed.borrow().controls.journey.maintenance {
            close_support(&closed);
        }
    });
    element("maintenance-dialog")
        .add_event_listener_with_callback("close", dialog_closed.as_ref().unchecked_ref())
        .unwrap();
    dialog_closed.forget();
    let routed = app.clone();
    let route = Closure::<dyn FnMut()>::new(move || {
        {
            let mut a = routed.borrow_mut();
            a.controls.journey.revision = a.controls.journey.revision.wrapping_add(1);
        }
        restore_route(&routed);
    });
    web_sys::window()
        .unwrap()
        .add_event_listener_with_callback("popstate", route.as_ref().unchecked_ref())
        .unwrap();
    route.forget();
    let copy = app.clone();
    let back = Closure::<dyn FnMut(web_sys::Event)>::new(move |_| {
        if document().hidden() {
            return;
        }
        copy.borrow_mut().controls.journey.returned = true;
        elapsed(&copy.borrow());
        super::poll_visible(&copy);
    });
    document()
        .add_event_listener_with_callback("visibilitychange", back.as_ref().unchecked_ref())
        .unwrap();
    back.forget();
    let copy = app.clone();
    let tick = Closure::<dyn FnMut()>::new(move || {
        elapsed(&copy.borrow());
        super::poll_visible(&copy);
    });
    web_sys::window()
        .unwrap()
        .set_interval_with_callback_and_timeout_and_arguments_0(
            tick.as_ref().unchecked_ref(),
            15000,
        )
        .unwrap();
    tick.forget();
    let copy = app.clone();
    let resume = Closure::<dyn FnMut(web_sys::Event)>::new(move |_| {
        let id = copy.borrow().controls.journey.follow_case;
        if let Some(id) = id {
            dispatch(copy.clone(), Command::Open(id));
        }
    });
    element("resume-case")
        .add_event_listener_with_callback("click", resume.as_ref().unchecked_ref())
        .unwrap();
    resume.forget();
    let copy = app.clone();
    let receipt_input = Closure::<dyn FnMut(web_sys::Event)>::new(move |_| render(&copy.borrow()));
    element("receipt-hash")
        .add_event_listener_with_callback("input", receipt_input.as_ref().unchecked_ref())
        .unwrap();
    receipt_input.forget();
    let copy = app.clone();
    let return_case = Closure::<dyn FnMut(web_sys::Event)>::new(move |_| {
        let id = copy
            .borrow()
            .controls
            .last_transaction
            .as_ref()
            .filter(|tx| !tx.stake && tx.hash.eq_ignore_ascii_case(&input("receipt-hash").value()))
            .and_then(|tx| tx.case_id);
        if let Some(id) = id {
            dispatch(copy.clone(), Command::Open(id));
        }
    });
    element("receipt-return-case")
        .add_event_listener_with_callback("click", return_case.as_ref().unchecked_ref())
        .unwrap();
    return_case.forget();
    render(&app.borrow());
}
