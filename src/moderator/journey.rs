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
            clear_action_review();
        }
        if view == View::Home && a.controls.journey.view == View::Case {
            a.controls.remember_position();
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
    } else {
        let dialog = element("maintenance-dialog").unchecked_into::<web_sys::HtmlDialogElement>();
        if dialog.open() {
            dialog.close();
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
        let saved = app.borrow().controls.resume.clone();
        if let Some(saved) = saved {
            let _ = open_known(app, &saved.profile.deployment.moderation.address, saved.id);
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
        clear_action_review();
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
    let journal = stake::journal(app);
    render_with(app, &journal);
    super::render_pending(app, &journal);
    super::render_submission_status(app);
    super::render_reveal_status(app, &journal);
}

pub(super) fn render_with(app: &App, journal: &Result<crate::moderator::requests::Family>) {
    monitoring(app);
    super::inline_image::render(app);
    let j = &app.controls.journey;
    hidden("case-back", j.view != View::Case);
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
    stake::render(app, journal);
    text("lookup-source",&app.profile.as_ref().map(|p|format!("Looking in contract {}. Saved-work links select their original contract automatically.",p.deployment.moderation.address)).unwrap_or_default());
    text(
        "cancel-home-read",
        if app.controls.home_paused {
            "Resume case discovery"
        } else {
            "Pause case discovery"
        },
    );
    hidden("cancel-home-read", false);
    hidden(
        "load-cases",
        app.controls.home_paused || !app.controls.discovery_error,
    );
    hidden("my-work", !app.controls.work_error);
    hidden("next-cases", app.controls.next.is_none());
    let vote_backup = backup_is_vote_step(app);
    let covered = vote_backup && selected(app)
        .and_then(|e| local_record(app, e))
        .and_then(|vote| app.vault.is_backed_up(&vote.context()))
        .unwrap_or(false);
    text("backup-picker-label", if vote_backup {
        "Select the file you saved"
    } else {
        "Select a saved recovery file"
    });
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
    text("unlock-vault", if app.vault.has_saved_data() == Ok(false) {
        "Create private storage"
    } else {
        "Unlock private storage"
    });
    let unlocking_new = j.view == View::Case
        && !j.maintenance
        && j.support == Some(Support::Recovery)
        && !j.restore_backup
        && !vote_backup;
    hidden("export-vault", restoring || unlocking_new);
    hidden("verify-backup", restoring || unlocking_new);
    text("verify-backup", "Verify selected file");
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
        if covered {
            "Recovery verified for this vote"
        } else if vote_backup {
            "Save and verify your recovery file"
        } else if restoring {
            "Restore a saved vote"
        } else {
            "Vote backups"
        },
    );
    text(
        "backup-instruction",
        if covered {
            "Keep your verified file and password until settlement. You can download another copy here."
        } else if vote_backup {
            "If your browser asks, choose Save. Then select the saved copy here so Moderator can verify this exact vote. You can also use an existing copy."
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
    let context = match (&app.profile, app.wallet.account.as_deref()) {
        (None, _) => "Official deployment unavailable".into(),
        (Some(p), Some(voter)) if app.wallet.connected => {
            let deployment = if p.purpose.is_standard() { "" } else { " · Earlier deployment" };
            format!("Connected · {}…{} · Chiado (10200){deployment}", &voter[..8], &voter[voter.len()-6..])
        }
        _ => app.wallet_status(),
    };
    if element("moderator-context").text_content().as_deref() != Some(&context) {
        text("moderator-context", &context);
    }
    text("setup-note", if app.wallet.reconnect {
        "Personal checks stopped. Reconnect to check your votes and deadlines. Public cases remain available."
    } else {
        "Read cases without a wallet. Connect to check your votes and deadlines."
    });
    text("discovery-heading", if app.wallet.connected { "Available to review" } else { "Public cases" });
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
                && app.wallet.connected
                && app.wallet.account.as_ref() == Some(&tx.voter)
                && app.profile.as_ref().is_some_and(|p| {
                    p.deployment.chain_id == tx.profile.deployment.chain_id
                        && p.deployment.moderation.address
                            == tx.profile.deployment.moderation.address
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

    let e = app.controls.selected.as_ref();
    // Keep existing receipt recovery beside the current duty, including after reload.
    // Home and case-loading states retain their original feedback locations.
    for (id, fallback) in [
        ("journal-problem", "pending-context"),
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
            "Workspace"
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
    let show_note = app.controls.reading.as_ref().is_some_and(|reading| {
        reading
            .review
            .as_ref()
            .is_some_and(|r| r.guidelines_text.is_some())
            && swarm_core::versioning::is_chiado_dec18(&reading.profile.deployment)
    });
    hidden("chiado-note", !show_note);
    if show_note && !element("chiado-terms").has_child_nodes() {
        text(
            "chiado-terms",
            crate::browser::presentation::CHIADO_DEC18_NOTE,
        );
    }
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
        text(
            "load-review",
            if app.controls.review_loading {
                "Loading materials…"
            } else {
                "Retry materials"
            },
        );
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
        hidden(
            "challenge-floor",
            !app.profile
                .as_ref()
                .is_some_and(|p| swarm_core::versioning::is_chiado_dec18(&p.deployment)),
        );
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
                    let earliest = earliest_reveal(s, schedule);
                    text(
                        "case-timing",
                        &format!(
                            "Check back by {}: reveal may open from then as voting finishes. Once it opens, you have {} to reveal; missing it can freeze your stake. Checks pause when hidden and stop when closed.",
                            moment(earliest),
                            view::duration(schedule.deadline.saturating_sub(schedule.opens_at))
                        ),
                    );
                }
            } else if !initial_a_below_floor(s) {
                text(
                    "case-timing",
                    &format!(
                        "Vote recorded. Current voting deadline: {}. Reveal timing is not yet verified; this page checks while visible. Older deployments can still need operator advancement.",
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
            participation.is_none()
                || !app.controls.case_current
                || j.support == Some(Support::Stake),
        );
        hidden("participation-stake", !stake_route);
        hidden("participation-browse", stake_route);
        let prepare = app.controls.case_current && !recorded && actions.allowed(Action::Commit) && review_opportunity(e);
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
        let terminal = matches!(s.case.phase, 5 | 6);
        let refund = app.controls.case_current && actions.allowed(Action::WithdrawRefund);
        let advance = app.controls.case_current && [
            Action::CloseCommitA,
            Action::CloseCommitB,
            Action::CloseReveal,
            Action::Draw,
            Action::CacheOutcome,
            Action::ExpireOutcome,
            Action::CloseChallenge,
        ].iter().any(|action| actions.allowed(*action));
        hidden("operator-section", terminal && !refund);
        hidden("operator-route", !advance && !refund);
        if !refund {
            text("refresh-action-time", "Refresh case evidence");
            let _ = element("refund").remove_attribute("aria-disabled");
        }
        hidden("operator-explanation", terminal);
        hidden("advance-hint", terminal);
        hidden("operator-refund-summary", !refund);
        text("operator-route", if terminal {
            "Optional submission refund"
        } else {
            "View optional case actions"
        });
        text("operator-heading", if terminal {
            "Optional submission refund"
        } else {
            "Optional: help complete this case"
        });
        text("progress-heading", if terminal { "Return the submission fee" } else { "Advance the case" });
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
        if j.support != Some(Support::Stake)
            && app.controls.case_current
            && !recorded
            && (1..=2).contains(&s.case.phase)
            && saved.is_err()
        {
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
    // Selected reveal controls are rendered together with their instruction.
        if !view::reveal_task(s) {
            hidden("reveal-controls", true);
        }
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
        hidden("progress-controls", !advance && !refund && view::draw_window(s) == view::DrawWindow::Unarmed);
        if !view::reveal_task(s) {
            hidden(
                "unlock-saved-vote",
                !(app.controls.case_current
                    && view::can_return_to_reveal(s)
                    && (!app.vault.is_unlocked() || saved.is_err())),
            );
            text(
                "unlock-saved-vote",
                if app.vault.is_unlocked() || app.vault.has_saved_data() == Ok(false) {
                    "Restore saved vote"
                } else {
                    "Unlock saved vote"
                },
            );
        }
        // Choice preparation is local. Corrections retain earlier encrypted secrets.
        text(
            "commit-duty",
            if recorded {
                view::own_duty(s, e.eligibility)
            } else {
                "You will need to return and reveal this vote. Missing the reveal can freeze your stake."
            },
        );
        text("operator-refund-summary", &if refund {
            refund_summary(app, s)
        } else {
            String::new()
        });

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
        } else if s.case.phase == 4 {
            text("settlement-heading", "Your vote · awaiting final outcome");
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
        urgent(app);
        elapsed_with(app);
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
        let details = element("removal-topics");
        details.set_text_content(None);
        for (i, r) in rows.iter().enumerate() {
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
            let row = document().create_element("span").unwrap();
            row.set_attribute("data-topic", &r.key).unwrap();
            row.set_text_content(Some(&format!("Topic {}: {status}\n{}", i + 1, r.key)));
            details.append_child(&row).unwrap();
            details.append_with_str_1("\n\n").unwrap();
        }
        details.append_with_str_1(&format!("Source block hash: {}", e.snapshot.source.hash)).unwrap();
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
    let journal=stake::journal(app);
    if document().hidden() {
        urgent(app);
    }
    elapsed_with(app);
    super::render_reveal_status(app,&journal);
}
fn elapsed_with(app:&App){
    for r in app
        .controls
        .browse
        .iter()
        .chain(&app.controls.opportunities)
    {
        if matches!(r.public.case.phase, 1 | 2 | 4) {
            if let Some(card) = document().get_element_by_id(&format!("browse-{}", r.public.id)) {
                if current_opportunity(&app.controls, r) {
                    field(&card, ".meta", &closing(&r.public.case));
                } else {
                    field(
                        &card,
                        ".meta",
                        &format!("Last checked at block {}", r.public.source.number),
                    );
                    field(
                        &card,
                        "span",
                        if r.personal.as_ref().is_some_and(|p| p.uncertain) {
                            "Eligibility unverified"
                        } else {
                            "Last checked · recheck needed"
                        },
                    );
                    field(&card, "button", "View case");
                }
            }
        }
    }
    let j = &app.controls.journey;
    let Some(e) = app.controls.selected.as_ref() else {
        if j.view == View::Case && !app.controls.case_loading {
            if let Some(r) = &app.controls.reading {
                public_status(app, r);
            }
        }
        return;
    };
    let elapsed = j
        .observed_at
        .zip(now())
        .map(|(then, now)| ((now - then).max(0.0) / 1000.0) as u64);
    let age = elapsed
        .map(|n| {
            format!(
                "Evidence checked {} ago (block {}).",
                format!("{} min {} sec", n / 60, n % 60),
                e.snapshot.source.number
            )
        })
        .unwrap_or_else(|| "Elapsed time unavailable. Refresh case evidence.".into());
    text("evidence-age", &age);
    let state = if document().hidden() || j.returned || !app.controls.case_current {
        monitor::Status::Rechecking
    } else {
        monitor::freshness(
            e.snapshot.source.timestamp,
            wall(),
            view::deadline(&e.snapshot)
                .map(|(_, at)| at)
                .filter(|at| *at > e.snapshot.source.timestamp),
        )
    };
    let prior_window = if e.reveal_schedule.is_none()
        && matches!(e.snapshot.case.phase, 1 | 2)
        && view::can_return_to_reveal(&e.snapshot)
    {
        app.controls
            .work
            .iter()
            .find(|(k, _)| {
                k.id == e.snapshot.case_id
                    && app.profile.as_ref().is_some_and(|p| {
                        p.deployment
                            .moderation
                            .address
                            .eq_ignore_ascii_case(&k.profile.deployment.moderation.address)
                    })
            })
            .and_then(|(_, r)| r.window.as_ref())
            .filter(|w| {
                w.round == e.snapshot.vote.round
                    && w.commitment
                        .eq_ignore_ascii_case(&e.snapshot.vote.commitment)
            })
    } else {
        None
    };
    let historical = state != monitor::Status::Verified;
    hidden("return-note", !historical);
    if historical {
        let message = if document().hidden() {
            "Checks paused. Deadlines still run."
        } else if j.returned && app.controls.polling.is_some() {
            "Back in view. Checking this case again."
        } else {
            "Current status not verified. Use the latest case check before acting."
        };
        text("return-note", message);
        text(
            "case-state",
            &format!("Last verified · {}", view::phase_label(&e.snapshot)),
        );
        let time = prior_window
            .map(historical_window)
            .unwrap_or_else(|| historical_time(&e.snapshot, e.reveal_schedule.as_ref()));
        text(
            "case-timing",
            &format!(
                "Last verified at block {}. {time}",
                e.snapshot.source.number
            ),
        );
        if view::can_return_to_reveal(&e.snapshot) && !app.busy && app.controls.pending.is_none() {
            text("next-step","Your saved vote may still need revealing. Recheck its deadline before relying on it.");
        }
        return;
    }
    if let Some(w) = prior_window {
        text("case-timing", &historical_window(w));
    }
}

pub(super) fn earliest_reveal(s: &CaseSnapshot, schedule: &RevealSchedule) -> u64 {
    if s.case.phase == 1 {
        let a_close = if s.case.commits_a >= 3 {
            s.schedule.deadline_a
        } else {
            s.schedule
                .deadline_a
                .min(s.source.timestamp.saturating_add(900))
        };
        let via_b = a_close.saturating_add(900).min(schedule.opens_at);
        if s.case.challenges == 0
            && s.initial_committee_floor
                .minimum()
                .is_some_and(|floor| Uint256::from_u64(s.case.commits_a.into()) < floor)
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
    }
}
// Keep the existing DOM node (including its button) for each case. Change
// ordering only on a safe flush, and only move cards that changed position.
struct Cards {
    root: web_sys::Element,
    index: u32,
}
impl Cards {
    fn new(id: &str) -> Self {
        let root = element(id);
        Self { index: 0, root }
    }
    fn put(
        &mut self,
        id: &str,
        key: Uint256,
        contract: &str,
        heading: &str,
        badge: &str,
        description: &str,
        timing: &str,
        label: &str,
        urgent: bool,
    ) {
        let card=document().get_element_by_id(id).unwrap_or_else(||{
            let card=document().create_element("article").unwrap();
            card.set_id(id);
            card.set_inner_html(r#"<span class="badge"></span><h3></h3><p class="hint"></p><p class="meta"></p><button type="button"></button>"#);
            let heading = format!("{id}-title");
            card.query_selector("h3").unwrap().unwrap().set_id(&heading);
            let button = card.query_selector("button").unwrap().unwrap();
            button.set_id(&format!("{id}-open"));
            button.set_attribute("aria-labelledby", &format!("{id}-open {heading}")).unwrap();
            card
        });
        card.set_class_name(if urgent { "work-card due" } else { "work-card" });
        field(&card, "span", badge);
        field(&card, "h3", heading);
        field(&card, ".hint", description);
        field(&card, ".meta", timing);
        let button = card.query_selector("button").unwrap().unwrap();
        if urgent {
            let _ = button.set_attribute("data-primary", "true");
        } else {
            let _ = button.remove_attribute("data-primary");
        }
        action(&button, key, contract, label);
        let next = self.root.children().item(self.index);
        if next.as_ref().is_none_or(|node| node.id() != id) {
            self.root
                .insert_before(&card, next.as_ref().map(|n| n.as_ref()))
                .unwrap();
        }
        self.index += 1;
    }
    fn finish(self) {
        while let Some(old) = self.root.children().item(self.index) {
            self.root.remove_child(&old).unwrap();
        }
    }
}
fn field(card: &web_sys::Element, selector: &str, value: &str) {
    let node = card.query_selector(selector).unwrap().unwrap();
    if node.text_content().as_deref() != Some(value) {
        node.set_text_content(Some(value));
    }
    if value.is_empty() {
        let _ = node.set_attribute("hidden", "");
    } else {
        let _ = node.remove_attribute("hidden");
    }
}
fn action(button: &web_sys::Element, id: Uint256, contract: &str, label: &str) {
    button
        .set_attribute("data-work-case", &id.to_decimal())
        .unwrap();
    button
        .set_attribute("data-case-contract", contract)
        .unwrap();
    if button.text_content().as_deref() != Some(label) {
        button.set_text_content(Some(label));
    }
}

fn timing(e: &evidence::Participation) -> String {
    let s = &e.snapshot;
    if let Some(t) = e
        .reveal_schedule
        .as_ref()
        .filter(|_| view::can_return_to_reveal(s))
    {
        if s.case.phase == 2 && s.case.commits_b >= 3 {
            return format!(
                "Reveal opens {} · Due by {}",
                moment(t.opens_at),
                moment(t.deadline)
            );
        }
        return format!(
            "Check back by {} · Timing can change",
            moment(earliest_reveal(s, t))
        );
    }
    view::deadline(s)
        .map(|(label, at)| format!("{label} · {}", moment(at)))
        .unwrap_or_default()
}

fn duty_status(
    row: &monitor::Duty<evidence::Participation>,
    e: &evidence::Participation,
) -> monitor::Status {
    let s = &e.snapshot;
    let end = view::deadline(s)
        .map(|(_, at)| at)
        .filter(|t| *t > s.source.timestamp);
    row.status(s.source.timestamp, wall(), end)
}

fn historical_time(s: &CaseSnapshot, schedule: Option<&RevealSchedule>) -> String {
    if let Some(t) = schedule.filter(|_| view::can_return_to_reveal(s)) {
        if s.case.phase == 2 && s.case.commits_b >= 3 {
            return format!(
                "Previous reveal window: {} to {}",
                moment(t.opens_at),
                moment(t.deadline)
            );
        }
        return format!(
            "Earlier check-back estimate: {}. Reveal time unverified.",
            moment(earliest_reveal(s, t))
        );
    }
    view::deadline(s)
        .map(|(label, at)| format!("{label} · {}", moment(at)))
        .unwrap_or_default()
}

fn work_time(e: &evidence::Participation, status: monitor::Status) -> String {
    let s = &e.snapshot;
    let line = if reveal_due(e) {
        monitor::deadline_text(
            status,
            &moment(s.case.phase_deadline),
            s.case.phase_deadline.saturating_sub(wall()),
        )
    } else if status != monitor::Status::Verified {
        let prior = historical_time(s, e.reveal_schedule.as_ref());
        if prior.is_empty() {
            "Last verified status".into()
        } else {
            format!("Last verified · {prior}")
        }
    } else {
        timing(e)
    };
    let at = format!("Block {} · {}", s.source.number, moment(s.source.timestamp));
    if line.is_empty() {
        at
    } else {
        format!("{line}\n{at}")
    }
}

fn monitoring(app: &App) {
    let c = &app.controls;
    let rechecking = c.work.iter().any(|(_, d)| d.rechecking())
        || c.journey.returned && c.selected.is_some() && c.polling.is_some();
    let status = monitor::message(
        app.wallet.connected,
        document().hidden(),
        rechecking,
        c.work_loading && c.work.is_empty(),
    );
    let status = if app.wallet.connected && !document().hidden() && c.incomplete_sources {
        "Some saved records are unavailable. Checking other known votes while visible."
    } else {
        status
    };
    let node = element("duty-monitor");
    if node.text_content().as_deref() != Some(status) {
        node.set_text_content(Some(status));
    }
}

fn historical_window(w: &monitor::Window) -> String {
    if w.fixed {
        format!(
            "Last verified reveal window: {} to {} (block {}). Recheck timing.",
            moment(w.opens),
            moment(w.deadline),
            w.block
        )
    } else {
        format!("Previous provisional window: {} to {} (block {}). Check back by {}. Timing may have changed.",moment(w.opens),moment(w.deadline),w.block,moment(w.check_by))
    }
}

fn hold_message(reason: &str) -> &'static str {
    match reason {
        "INCLUSION_BUDGET" | "WINDOW_EXPIRED" => "Last check found no safe time to reveal.",
        _ => "Reveal on hold. Recheck availability.",
    }
}
fn duty_card(
    check: Option<ClaimCheck>,
    hold: Option<&'static str>,
    row: &monitor::Duty<evidence::Participation>,
    e: &evidence::Participation,
) -> (String, String, String, &'static str, bool) {
    let s = &e.snapshot;
    let status = duty_status(row, e);
    let stale = status != monitor::Status::Verified;
    let due = reveal_due(e);
    let old = row.window.as_ref().filter(|_| e.reveal_schedule.is_none());
    let phase = if old.is_some() && !stale {
        "Schedule unverified"
    } else if stale {
        status.label()
    } else {
        view::phase_label(s)
    };
    let duty = if old.is_some() {
        "Your vote is saved. The current reveal window could not be checked."
    } else if stale && s.vote.settled {
        "Settled at the last verified check."
    } else if stale {
        "Check the latest case state before acting."
    } else if let Some(reason) = hold {
        hold_message(reason)
    } else if let Some(check) = check {
        match check {
            ClaimCheck::Final => "Settlement receipt finalized. Refresh vote status before acting.",
            ClaimCheck::Pending => "A settlement request is already open. Do not send again.",
            ClaimCheck::History => "Check transaction history before settling.",
            ClaimCheck::OtherPending => "Check the pending request before settling.",
        }
    } else {
        view::own_duty(s, e.eligibility)
    };
    let desc = match view::verdict(&s.case) {
        Some(v) => format!("{v} · {duty}"),
        None => duty.into(),
    };
    let time = old
        .map(historical_window)
        .unwrap_or_else(|| work_time(e, status));
    let label = if s.vote.settled {
        "View completed vote"
    } else if stale || old.is_some() || hold.is_some() {
        "Check saved vote"
    } else if due && wall() >= s.case.phase_deadline {
        "Check reveal status"
    } else if due {
        "Continue to reveal"
    } else if let Some(check) = check {
        check.label()
    } else if case_actions(s, e.eligibility).allowed(Action::Claim) {
        "Open settlement"
    } else if Uint256::hex(&s.vote.commitment) != Ok(Uint256::ZERO) {
        "View vote and timing"
    } else {
        "Continue review"
    };

    (
        phase.to_owned(),
        desc,
        time,
        label,
        due && !stale && hold.is_none(),
    )
}
fn refresh_duty_labels(app: &App) {
    let mut checks = claim_checks(app);
    monitoring(app);
    for (id, row) in &app.controls.work {
        let Ok(e) = &row.value else { continue };
        if let Some(card) = document().get_element_by_id(&format!("work-card-{}", id.key())) {
            let (phase, desc, time, label, highlight) =
                duty_card(checks(&id.profile, e), app.controls.hold_reason(&id.profile, &e.snapshot), row, e);
            field(&card, "span", &phase);
            field(&card, ".hint", &desc);
            field(&card, ".meta", &time);
            field(&card, "button", label);
            card.set_class_name(if highlight {
                "work-card due"
            } else {
                "work-card"
            });
            if let Some(button) = card.last_element_child() {
                if highlight {
                    let _ = button.set_attribute("data-primary", "true");
                } else {
                    let _ = button.remove_attribute("data-primary");
                }
            }
        }
    }
}
fn deadline_label(at: u64) -> String {
    monitor::deadline_text(
        monitor::Status::Verified,
        &moment(at),
        at.saturating_sub(wall()),
    )
}
fn reveal_due(e: &evidence::Participation) -> bool {
    case_actions(&e.snapshot, e.eligibility).allowed(Action::Reveal)
}
fn matching_review(saved: &Interrupted, p: &ModeratorProfile, row: &evidence::Opportunity) -> bool {
    saved.key.id == row.public.id
        && deployment_id(&saved.key.profile) == deployment_id(p)
        && saved.reading.same_review(p, &row.public)
}

pub(super) fn work_rows(app: &App) -> Result<()> {
    let c = &app.controls;
    let mut checks = claim_checks(app);
    let mut limit = limits_for(app);
    let mut rows = c.work.iter().collect::<Vec<_>>();
    rows.sort_by_cached_key(|(key, result)| {
        let priority = result
            .value
            .as_ref()
            .map(|e| {
                let s = &e.snapshot;
                let order = view::work_order(s, e.eligibility);
                if order.0 == 0
                    && (duty_status(result, e) != monitor::Status::Verified
                        || e.uncertain
                        || c.hold_reason(&key.profile, s).is_some()
                        || limit(&key.profile).is_some())
                {
                    (1, order.1)
                } else {
                    order
                }
            })
            .unwrap_or((1, 0));
        (priority, key.key())
    });
    let mut active = Cards::new("work-list");
    let mut waiting = Cards::new("waiting-list");
    let mut completed = Cards::new("completed-list");
    let current = crate::browser::official::current()?;
    for (key, r) in rows {
        let id = format!("work-card-{}", key.key());
        let contract = &key.profile.deployment.moderation.address;
        let prefix = if contract != &current.deployment.moderation.address {
            "Earlier case"
        } else {
            "Case"
        };
        let Ok(e) = &r.value else {
            active.put(
                &id,
                key.id,
                contract,
                &format!("{prefix} {}", key.id),
                "Check incomplete",
                "Could not verify this saved vote.",
                "",
                "Retry case",
                false,
            );
            continue;
        };
        let s = &e.snapshot;
        let status = duty_status(r, e);
        let stale = status != monitor::Status::Verified;
        let name = c
            .titles
            .get(&s.case.meta_hash)
            .filter(|(_, _, topics)| *topics == e.topics)
            .map(|(name, _, _)| name.clone())
            .unwrap_or_else(|| view::question(&s.case));
        let title = format!("{prefix} {} · {name}", key.id);
        let list = if s.vote.settled {
            &mut completed
        } else if stale {
            &mut active
        } else if matches!(
            view::work_kind(s, e.eligibility),
            view::WorkKind::Waiting | view::WorkKind::Other
        ) && !view::can_return_to_reveal(s)
        {
            &mut waiting
        } else {
            &mut active
        };
        let (phase, desc, time, label, highlight) = duty_card(
            checks(&key.profile, e), c.hold_reason(&key.profile, s), r, e,
        );
        list.put(
            &id, key.id, contract, &title, &phase, &desc, &time, label, highlight,
        );
    }
    for saved in c.places().rev() {
        let key = &saved.key;
        if c.work.iter().any(|(k, _)| k.key() == key.key())
            || c.resume.as_ref().is_some_and(|r| r.key() == key.key())
        {
            continue;
        }
        let title = title(app, &saved.reading.case);
        let candidate = c.browse.iter().chain(&c.opportunities).find(|r| {
            r.public.id == key.id && deployment_id(&current) == deployment_id(&key.profile)
        });
        let (badge, label) = match candidate {
            Some(r)
                if current_opportunity(c, r)
                    && matching_review(saved, &current, r)
                    && (vote_ready(r) || challenge_ready(r))
                    && limit(&current).is_none() =>
            {
                ("In progress", "Resume review")
            }
            Some(r)
                if !c.home_paused
                    && !c.discovery_error
                    && !c.failed(key.id)
                    && r.public.source.timestamp >= r.public.case.phase_deadline =>
            {
                ("Review window ended", "View case")
            }
            _ => ("Saved review", "Check case"),
        };
        active.put(
            &format!("interrupted-{}", key.key()),
            key.id,
            &key.profile.deployment.moderation.address,
            &title,
            badge,
            "Saved in this page. Reloading clears review positions.",
            "",
            label,
            false,
        );
    }
    active.finish();
    waiting.finish();
    completed.finish();
    let n = element("waiting-list").child_element_count();
    hidden("waiting-work", n == 0);
    text("waiting-label", &format!("Following your votes ({n})"));
    hidden(
        "completed-work",
        element("completed-list").child_element_count() == 0,
    );
    Ok(())
}

pub(super) fn transition_due(row: &evidence::Opportunity) -> bool {
    transition_at(row, wall())
}
pub(super) fn transition_at(row: &evidence::Opportunity, t: u64) -> bool {
    row.public.case.phase_deadline <= t
        || row
            .personal
            .as_ref()
            .and_then(|p| p.next_widen)
            .is_some_and(|at| t >= at)
}
pub(super) fn fresh(row: &evidence::Opportunity) -> bool {
    fresh_at(row, wall())
}
fn fresh_at(row: &evidence::Opportunity, now: u64) -> bool {
    now.abs_diff(row.public.source.timestamp) < 90 && !transition_at(row, now)
}

pub(super) fn wall() -> u64 {
    (js_sys::Date::now() / 1000.0) as u64
}

pub(super) fn vote_ready(row: &evidence::Opportunity) -> bool {
    row.personal.as_ref().is_some_and(|e| {
        !e.uncertain && case_actions(&e.snapshot, e.eligibility).allowed(Action::Commit)
    })
}
fn challenge_ready(row: &evidence::Opportunity) -> bool {
    row.personal.as_ref().is_some_and(|e| {
        !e.uncertain
            && e.challenge_bound
            && case_actions(&e.snapshot, e.eligibility).allowed(Action::Challenge)
    })
}
// Use the same allocation for admission, Home, titles and the next-case link.
// The ordering is a suggestion only. Every action still needs fresh case evidence.
pub(super) const POOL: usize = 64;
const URGENT_SECONDS: u64 = 300;

fn below_floor(case: &CaseInfo, snapshot: Option<&CaseSnapshot>) -> bool {
    let minimum = snapshot
        .and_then(|s| s.initial_committee_floor.minimum())
        .unwrap_or_else(|| Uint256::from_u64(3));
    let committee = snapshot.and_then(committee_at).unwrap_or(case.phase);
    let votes = if committee == 1 {
        case.commits_a
    } else {
        case.commits_b
    };
    Uint256::from_u64(votes.into()) < minimum
}

fn allocate<T: std::borrow::Borrow<evidence::Opportunity>>(
    mut rows: Vec<T>,
    who: Option<&str>,
    state: &super::State,
    now: u64,
    start: usize,
) -> (Vec<T>, usize) {
    let mut urgent = Vec::new();
    let mut needed = Vec::new();
    let mut extra = Vec::new();
    let mut challenges = Vec::new();
    let mut other = Vec::new();
    for item in rows.drain(..) {
        let r = item.borrow();
        let case = &r.public.case;
        let public = who.is_none();
        if state.failed(r.public.id)
            || !fresh_at(r, now)
            || r.public.source.timestamp >= case.phase_deadline
        {
            other.push(item);
        } else if challenge_ready(r) || (public && case.phase == 4) {
            if case.phase_deadline.saturating_sub(now) <= URGENT_SECONDS {
                urgent.push(item);
            } else {
                challenges.push(item);
            }
        } else if vote_ready(r) || (public && matches!(case.phase, 1 | 2)) {
            if below_floor(case, r.personal.as_ref().map(|p| &p.snapshot)) {
                needed.push(item)
            } else {
                extra.push(item)
            }
        } else {
            other.push(item);
        }
    }
    // Earliest deadlines first. Keep the account-specific tie break.
    for group in [
        &mut urgent,
        &mut needed,
        &mut extra,
        &mut challenges,
        &mut other,
    ] {
        group.sort_by_cached_key(|item| {
            let r = item.borrow();
            let case = &r.public.case;
            (
                std::cmp::Reverse(case.phase_deadline),
                swarm_core::keccak256_hex(
                    format!("{}:{}:{}", who.unwrap_or(""), r.public.id, case.challenges).as_bytes(),
                ),
            )
        });
    }
    // Give below-minimum votes twice the turns. No active group can fill
    // the list before another gets a turn. Empty groups cost no slots.
    let mut groups = [urgent, needed, extra, challenges];
    let mut turns = [0, 1, 1, 2, 3];
    turns.rotate_left(start % 5);
    let available = groups.iter().map(Vec::len).sum();
    while rows.len() < available {
        for i in turns {
            rows.extend(groups[i].pop());
        }
    }
    rows.extend(other.into_iter().rev());
    (rows, available)
}

pub(super) fn retain_opportunities(
    c: &mut super::State,
    who: Option<&str>,
    now: u64,
    checked: &[Uint256],
) {
    let (mut pool, available) = allocate(std::mem::take(&mut c.opportunities), who, c, now, 0);
    // A displaced case gets a real place after a fresh eligible read.
    // Protect the leading suggestions and never displace eligibility with a hint.
    if available > POOL {
        pool[POOL - 3..available].sort_by_key(|r| {
            let id = r.public.id;
            c.rechecks
                .iter()
                .position(|job| job.id == id)
                .map(|position| {
                    (
                        checked
                            .iter()
                            .position(|key| *key == id)
                            .unwrap_or(usize::MAX),
                        position,
                    )
                })
                .unwrap_or((usize::MAX, usize::MAX))
        });
    }
    // Incidental reads must not demote eligible cases still waiting for space.
    c.rechecks.retain_mut(|job| {
        if job.failed() || !checked.contains(&job.id) {
            return true;
        }
        if let Some(row) = pool[POOL.min(available)..available]
            .iter()
            .find(|r| r.public.id == job.id)
        {
            // Keep queue position but use the newly verified schedule.
            *job = Recheck::row(row, false);
            return true;
        }
        false
    });
    for row in pool.drain(POOL.min(pool.len())..) {
        if !row.personal.as_ref().is_some_and(|p| p.uncertain) {
            c.schedule(Recheck::row(&row, false));
        }
    }
    c.opportunities = pool;
}

pub(super) fn rank(app: &App, all: bool) -> Vec<&evidence::Opportunity> {
    let c = &app.controls;
    let mut seen = BTreeSet::new();
    let rows = c
        .browse
        .iter()
        .chain(
            c.opportunities
                .iter()
                .filter(|_| all || c.page_start.is_none()),
        )
        .filter(|r| seen.insert(r.public.id))
        .collect::<Vec<_>>();
    let who = app
        .wallet
        .account
        .as_deref()
        .filter(|_| app.wallet.connected);
    allocate(
        rows,
        who,
        c,
        wall(),
        if all { c.suggestion_turn } else { 0 },
    )
    .0
}

fn current_opportunity(c: &super::State, row: &evidence::Opportunity) -> bool {
    !c.discovery_error && !c.home_paused && !c.failed(row.public.id) && fresh(row)
}

fn title(app: &App, row: &evidence::PublicCase) -> String {
    let kind = if row.case.action_type == 1 {
        "Removal"
    } else {
        "Publication"
    };
    match app
        .controls
        .titles
        .get(&row.case.meta_hash)
        .filter(|(_, _, topics)| topics == &row.topics)
    {
        Some((name, _, _)) => format!("{name} · {kind} #{}", row.id),
        None => format!("{kind} #{}", row.id),
    }
}
fn closing(case: &CaseInfo) -> String {
    let left = case.phase_deadline.saturating_sub(wall());
    let kind = if case.phase == 4 {
        "Challenge"
    } else {
        "Voting"
    };
    if left == 0 {
        return "Checking the closing time…".into();
    }
    format!(
        "{kind} · ~{} min left · {}",
        left.div_ceil(60),
        moment(case.phase_deadline)
    )
}
pub(super) fn browse_rows(app: &App) {
    let c = &app.controls;
    let mut active = Cards::new("browse-list");
    let mut later = Cards::new("later-list");
    let Ok(profile) = crate::browser::official::current() else {
        return;
    };
    let address = &profile.deployment.moderation.address;
    let mut incomplete = c.rechecks.iter().any(Recheck::failed) || c.discovery_error;
    let limit = send_limit(app, &profile);
    for row in rank(app, false) {
        let e = &row.public;
        let case = &e.case;
        let vote = vote_ready(row);
        let challenge = challenge_ready(row);
        let open = matches!(case.phase, 1 | 2 | 4) && e.source.timestamp < case.phase_deadline;
        let current = current_opportunity(c, row);
        let useful = current && open && (!app.wallet.connected || vote || challenge);
        let unknown = row.personal.as_ref().is_some_and(|p| p.uncertain);
        incomplete |= unknown || open && !current;
        let badge = if !open {
            public_phase(case.phase)
        } else if unknown {
            "Eligibility unverified"
        } else if !current {
            "Last checked · recheck needed"
        } else if useful && limit == Some(SendLimit::History) {
            "Review only · check saved requests"
        } else if useful && limit == Some(SendLimit::Pending) {
            "Review only · transaction pending"
        } else if challenge {
            if case.phase_deadline.saturating_sub(wall()) <= URGENT_SECONDS {
                "Optional challenge closing soon"
            } else {
                "Optional challenge"
            }
        } else if vote && below_floor(case, row.personal.as_ref().map(|p| &p.snapshot)) {
            "Participation needed"
        } else if vote {
            "Extra votes welcome"
        } else if row
            .personal
            .as_ref()
            .is_some_and(|p| Uint256::hex(&p.snapshot.vote.commitment) != Ok(Uint256::ZERO))
        {
            "Already participated"
        } else if app.wallet.connected {
            "Unavailable for this account"
        } else {
            public_phase(case.phase)
        };
        let details = c
            .titles
            .get(&case.meta_hash)
            .filter(|(_, _, keys)| keys == &e.topics)
            .map_or("", |(_, t, _)| t.as_str());
        let time = if !open {
            String::new()
        } else if current {
            closing(case)
        } else {
            format!("Last checked at block {}", e.source.number)
        };
        let label = if !useful {
            "View case"
        } else if challenge {
            "Review outcome"
        } else {
            "Review case"
        };
        let list = if useful { &mut active } else { &mut later };
        list.put(
            &format!("browse-{}", e.id),
            e.id,
            address,
            &title(app, e),
            badge,
            details,
            &time,
            label,
            false,
        );
    }
    let empty = active.index == 0;
    active.finish();
    later.finish();
    hidden(
        "later-cases",
        element("later-list").child_element_count() == 0,
    );
    hidden("latest-cases", c.page_start.is_none());
    if c.discovery_checked || c.discovery_error {
        let mut note = if c.home_paused {
            "Case discovery paused. Known votes are checked while connected and visible.".to_owned()
        } else if c.discovery_error {
            "Case list check failed. Retry discovery or open a case by number.".to_owned()
        } else if incomplete {
            "Some checks are incomplete. Retrying while visible.".to_owned()
        } else if empty {
            "No available reviews verified here.".to_owned()
        } else if limit == Some(SendLimit::History) {
            "You can read cases while saved requests need checking.".to_owned()
        } else if limit == Some(SendLimit::Pending) {
            "You can read while your saved request is checked.".to_owned()
        } else if !app.wallet.connected {
            "Read any case. Connect to see where you can vote.".to_owned()
        } else {
            String::new()
        };
        if c.page_start.is_some() {
            note.push_str(" Viewing older cases. Back to latest shows current suggestions.");
        } else if !c.home_paused {
            note.push_str(&format!(" Up to {POOL} tracked suggestions plus this page. Browse older cases or open one by number."));
        }
        if !c.home_paused && !c.discovery_error {
            if c.arrivals.through < c.arrivals.newest {
                note.push_str(" Catching up on new cases.");
            } else if c.scan_cursor.is_some() {
                note.push_str(" Checking older cases…");
            }
            if c.scan_limited {
                note.push_str(" Some checks exceeded the queue limit. Coverage is incomplete.");
            }
        }
        text("discovery-note", note.trim());
    }
}

pub(super) fn case_receipt(app: &App) -> bool {
    let last = app.controls.last_transaction.as_ref().filter(|tx| {
        app.controls.journey.view == View::Case
            && !tx.stake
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
                .map(|e| e.snapshot.case_id)
                .or_else(|| app.controls.reading.as_ref().map(|r| r.case.id))
                .or(app.controls.journey.follow_case) == tx.case_id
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
        let label = record
            .map(|r| crate::moderator::requests::label(&r.action))
            .unwrap_or("transaction");
        let summary = if let Some(r) = record.filter(|r| !r.settled) {
            app.controls.request_message(r)
        } else {
            let result = match record.and_then(|r| r.resolved_outcome()) {
                Some("confirmed") => match record.map(|r| r.action.as_str()) {
                    Some("reveal") => "confirmed and final. Keep your recovery file. Check settlement when the case ends.",
                    Some("commit") => "confirmed and final. Check the current case for reveal timing. Keep your backup.",
                    Some("challenge(uint256,uint8,uint8)" | "challenge(uint256)") => "confirmed and final. Your challenge vote is public. Settle after the final outcome.",
                    Some("withdrawRefund(uint256)") => "confirmed and final. The refund went to the account that opened this case.",
                    _ => "confirmed and final. Check the current case for any remaining duty.",
                },
                Some("reverted") => "reverted and final. The action failed. Check the current case.",
                Some("cancelled") => "cancelled and final. Check the current case.",
                _ if rows.is_none() => "status unavailable. Retry saved requests. Do not send again.",
                _ => "outcome unverified. Check transaction history. Do not send again.",
            };
            format!("Case {} · {label} {result} Account {}.", tx.case_id.unwrap(), tx.voter)
        };
        text("case-send-summary", &summary);
        let check = element("case-check-receipt");
        let focused = document().active_element().is_some_and(|el| el == check);
        let complete = record.is_some_and(|r| r.settled);
        let checking = app.busy || app.controls.retries.values().any(|f| f.running);
        hidden("case-check-receipt", !focused && (rows.is_none() || complete));
        if focused && (complete || checking || rows.is_none()) {
            let _ = check.set_attribute("aria-disabled", "true");
        } else {
            let _ = check.remove_attribute("aria-disabled");
            disabled("case-check-receipt", checking || complete || rows.is_none());
        }
        if record.is_some_and(|r| !r.settled) {
            return true;
        }
    }
    false
}

// Navigation only. A clear journal is not permission to sign or disclose.
#[derive(Clone, Copy, PartialEq, Eq)]
enum SendLimit {
    Pending,
    History,
}

fn send_limit(app: &App, profile: &ModeratorProfile) -> Option<SendLimit> {
    if !app.wallet.connected {
        return None;
    }
    let Some(voter) = app.wallet.account.as_deref() else {
        return Some(SendLimit::History);
    };
    match crate::moderator::requests::blocking(profile, voter) {
        Ok(Some((_, request))) if request.hash.is_none() => Some(SendLimit::History),
        Ok(Some(_)) => Some(SendLimit::Pending),
        Err(_) => Some(SendLimit::History),
        Ok(None) if app.controls.history_unavailable(Some(profile)) => Some(SendLimit::History),
        Ok(None) => None,
    }
}

struct Reminder<'a> {
    key: &'a KnownCase,
    at: u64,
    uncertain: bool,
    was_reveal: bool,
    hold: Option<&'static str>,
    limit: Option<SendLimit>,
}

impl Reminder<'_> {
    fn takes_priority(&self) -> bool {
        !self.uncertain && self.hold.is_none() && self.limit.is_none()
    }
}

// Read at most once per deployment for this pass, including older cases.
fn claim_checks(app: &App) -> impl FnMut(&ModeratorProfile, &evidence::Participation) -> Option<ClaimCheck> + '_ {
    let mut receipts = std::collections::BTreeMap::new();
    let mut limit = limits_for(app);
    move |profile, e| {
        let s = &e.snapshot;
        if !case_actions(s, e.eligibility).allowed(Action::Claim) {
            return None;
        }
        let Some(voter) = app.wallet.account.as_deref().filter(|_| app.wallet.connected) else {
            return Some(ClaimCheck::History);
        };
        let rows = receipts.entry(deployment_id(profile)).or_insert_with(|| {
            crate::moderator::requests::load(profile, voter).map(|rows| {
                let mut claims = std::collections::BTreeMap::new();
                for row in rows.iter().filter(|r| r.action == Action::Claim.signature()) {
                    if let Some(id) = &row.case_id {
                        claims.insert(id.clone(), ClaimCheck::receipt(row));
                    }
                }
                claims
            })
        });
        let Ok(rows) = rows else { return Some(ClaimCheck::History) };
        rows.get(&s.case_id.to_decimal()).copied().flatten().or_else(|| limit(profile).map(|l| match l {
            SendLimit::Pending => ClaimCheck::OtherPending,
            SendLimit::History => ClaimCheck::History,
        }))
    }
}

// Share journal reads only within this render. Never cache authorization.
fn limits_for(app: &App) -> impl FnMut(&ModeratorProfile) -> Option<SendLimit> + '_ {
    let mut limits = std::collections::BTreeMap::new();
    move |p| {
        *limits
            .entry(deployment_id(p))
            .or_insert_with(|| send_limit(app, p))
    }
}

fn due<'a>(
    app: &'a App,
    limit: &mut impl FnMut(&ModeratorProfile) -> Option<SendLimit>,
) -> Option<Reminder<'a>> {
    if !app.wallet.connected {
        return None;
    }
    let c = &app.controls;
    let now = wall();
    c.work
        .iter()
        .filter_map(|(key, row)| {
            let e = row.value.as_ref().ok()?;
            let s = &e.snapshot;
            if !view::can_return_to_reveal(s) {
                return None;
            }
            let was_reveal = reveal_due(e);
            let at = if was_reveal {
                s.case.phase_deadline
            } else {
                let t = e.reveal_schedule.as_ref().map_or_else(
                    || {
                        row.window
                            .as_ref()
                            .map_or(s.case.phase_deadline, |w| w.check_by)
                    },
                    |t| earliest_reveal(s, t),
                );
                if t > now {
                    return None;
                }
                t
            };
            if c.journey.view == View::Case
                && c.case_current
                && !c.journey.returned
                && c.selected.as_ref().is_some_and(|active| {
                    active.snapshot.case_id == key.id
                        && app.profile.as_ref().is_some_and(|p| {
                            p.deployment.moderation.address
                                == key.profile.deployment.moderation.address
                        })
                        && active.snapshot.source.number >= s.source.number
                })
            {
                return None;
            }
            let uncertain = !was_reveal
                || e.uncertain
                || now >= at
                || duty_status(row, e) != monitor::Status::Verified;
            Some(Reminder {
                key,
                at,
                uncertain,
                was_reveal,
                hold: c.hold_reason(&key.profile, s),
                limit: limit(&key.profile),
            })
        })
        .min_by_key(|r| (!r.takes_priority(), r.uncertain, r.at <= now, r.at))
}

// Preserve an in-use navigation target, never its old urgency or instructions.
fn update_offer(id: &str, next: Option<(Uint256, &str, &str, &str, &str)>) {
    let parent = element(id);
    if parent.child_element_count() == 0 {
        if next.is_none() {
            hidden(id, true);
            return;
        }
        parent.set_inner_html("<strong></strong><span></span>");
    }
    let mut current = None;
    let mut retained = false;
    let buttons = parent.query_selector_all("button").unwrap();
    for i in 0..buttons.length() {
        let button = buttons
            .item(i)
            .unwrap()
            .dyn_into::<web_sys::Element>()
            .unwrap();
        let case = button.get_attribute("data-work-case").unwrap_or_default();
        if next.is_some_and(|(n, address, ..)| {
            case == n.to_decimal()
                && button.get_attribute("data-case-contract").as_deref() == Some(address)
        }) {
            current = Some(button);
        } else if button.has_attribute("data-pointed")
            || button.matches(":hover,:focus,:active").unwrap_or(false)
        {
            let label = format!("Open case {case}");
            if button.text_content().as_deref() != Some(&label) {
                button.set_text_content(Some(&label));
            }
            button.set_class_name("utility");
            retained = true;
        } else {
            let _ = parent.remove_child(&button);
        }
    }
    if let Some((case, address, heading, description, label)) = next {
        field(&parent, "strong", heading);
        field(&parent, "span", description);
        let button = current.unwrap_or_else(|| {
            let b = document().create_element("button").unwrap();
            b.set_attribute("type", "button").unwrap();
            parent.append_child(&b).unwrap();
            b
        });
        button.set_class_name("");
        action(&button, case, address, &format!("{label} · Case {case}"));
    } else {
        field(&parent, "strong", "");
        field(&parent, "span", "");
    }
    hidden(id, next.is_none() && !retained);
}

fn offer(id: &str, case: Uint256, address: &str, heading: &str, description: &str, label: &str) {
    update_offer(id, Some((case, address, heading, description, label)));
}

// Keep deadline information independent of card ordering and input focus.
// It offers only navigation; the selected case must verify both reveal guards.

pub(super) fn urgent(app: &App) {
    render_alert(app, due(app, &mut limits_for(app)));
}

fn render_alert(app: &App, job: Option<Reminder<'_>>) -> bool {
    refresh_duty_labels(app);
    let c = &app.controls;
    let priority = job.as_ref().is_some_and(Reminder::takes_priority);
    if let Some(job) = job {
        if priority {
            update_offer("workspace-return", None);
        }
        let label = if priority {
            "Go to saved vote"
        } else {
            "Check saved vote"
        };
        let Reminder {
            key,
            at,
            uncertain,
            was_reveal,
            hold,
            limit,
        } = job;
        let message = if !was_reveal {
            format!(
                "Earlier check-back time: {}. Check whether reveal has opened.",
                moment(at)
            )
        } else if uncertain {
            format!(
                "Last verified reveal deadline: {}. Current status unknown.",
                moment(at)
            )
        } else if let Some(reason) = hold {
            format!("{} · {}", deadline_label(at), hold_message(reason))
        } else {
            deadline_label(at)
        };
        let warning = match limit {
            Some(SendLimit::Pending) => "Check the pending transaction before another send. Missing a reveal can freeze your stake.",
            Some(SendLimit::History) => "Check saved requests before sending. Missing a reveal can freeze your stake.",
            None => "Missing a reveal can freeze your stake.",
        };
        offer(
            "workspace-alert",
            key.id,
            &key.profile.deployment.moderation.address,
            &format!("Case {} · {message}", key.id),
            warning,
            label,
        );
    } else {
        update_offer("workspace-alert", None);
    }
    if !app.wallet.connected || c.journey.view != View::Case || c.selected.is_none() {
        update_offer("workspace-return", None);
    }
    priority
}

pub(super) fn continuation(app: &App) {
    let mut limit = limits_for(app);
    if render_alert(app, due(app, &mut limit)) {
        return;
    }
    let c = &app.controls;
    if c.journey.view != View::Case
        || !app.wallet.connected
        || c.case_loading
        || c.journey.support.is_some()
    {
        update_offer("workspace-return", None);
        return;
    }
    let Some(active) = c.selected.as_ref() else {
        update_offer("workspace-return", None);
        return;
    };
    let s = &active.snapshot;
    let used = Uint256::hex(&s.vote.commitment).is_ok_and(|v| v != Uint256::ZERO);
    let actions = case_actions(s, active.eligibility);
    // Unverified evidence on this case cannot decide what is available on another.
    let current = c.case_current
        && app.profile.as_ref().is_some_and(|p| limit(p).is_none())
        && !c.journey.returned
        && monitor::freshness(
            s.source.timestamp,
            wall(),
            view::deadline(s)
                .map(|(_, at)| at)
                .filter(|at| *at > s.source.timestamp),
        ) == monitor::Status::Verified;
    let focus_reveal = actions.allowed(Action::Reveal)
        && view::can_return_to_reveal(s)
        && super::current_reveal_hold(app).is_none();
    let mut checks = claim_checks(app);
    if current && (focus_reveal || (actions.allowed(Action::Claim)
        && case_submission_request(app).is_ok_and(|r| r.as_ref().and_then(ClaimCheck::receipt).is_none()))) {
        update_offer("workspace-return", None);
        return;
    }
    let extra_vote = current && !used && actions.allowed(Action::Commit);
    let same = |address: &str, id: Uint256| {
        s.case_id == id
            && app.profile.as_ref().is_some_and(|p| {
                p.deployment
                    .moderation
                    .address
                    .eq_ignore_ascii_case(address)
            })
    };
    // Check each settlement's own family before choosing between cases.
    let settlement = c
        .work
        .iter()
        .filter_map(|(key, row)| {
            let e = row.value.as_ref().ok()?;
            let s = &e.snapshot;
            if same(&key.profile.deployment.moderation.address, key.id)
                || e.uncertain
                || duty_status(row, e) != monitor::Status::Verified
                || !case_actions(s, e.eligibility).allowed(Action::Claim)
            {
                return None;
            }
            Some((key, s, checks(&key.profile, e)))
        })
        .min_by_key(|(_, s, restriction)| (restriction.is_some(), s.case.finalized_at));
    let show_settlement = |key: &KnownCase,
                           snapshot: &CaseSnapshot,
                           restriction: Option<ClaimCheck>| {
        let summary = view::verdict(&snapshot.case).unwrap_or_else(|| "Review your vote".into());
        let heading = match restriction {
            Some(ClaimCheck::OtherPending) => "Settlement · check pending request first",
            Some(ClaimCheck::History) => "Settlement · check saved requests first",
            Some(ClaimCheck::Final) => "Settlement receipt finalized",
            Some(ClaimCheck::Pending) => "Settlement request in progress",
            None => "Your vote needs settlement",
        };
        offer(
            "workspace-return",
            key.id,
            &key.profile.deployment.moderation.address,
            heading,
            &format!("Case {} · {summary}", key.id),
            restriction.map_or("Review settlement", ClaimCheck::label),
        );
    };
    if let Some((key, s, None)) = settlement {
        show_settlement(key, s, None);
        return;
    }
    // A verified personal duty stays reachable while reviewing another case.
    // Its link navigates only; it never authorizes a claim.
    if extra_vote && below_floor(&s.case, Some(s)) {
        // Keep a finalized receipt reachable during review, without asking
        // for a second claim or displacing an actionable settlement.
        if let Some((key, snapshot, Some(ClaimCheck::Final))) = settlement {
            show_settlement(key, snapshot, Some(ClaimCheck::Final));
        } else {
            update_offer("workspace-return", None);
        }
        return;
    }
    let public = crate::browser::official::current()
        .ok()
        .filter(|_| !c.home_paused && !c.discovery_error);
    let Some(p) = public else {
        if let Some((key, s, restriction)) = settlement {
            show_settlement(key, s, restriction);
        } else {
            update_offer("workspace-return", None);
        }
        return;
    };
    let address = &p.deployment.moderation.address;
    let restriction = limit(&p);
    let mut candidates = rank(app, true);
    candidates.retain(|r| {
        current_opportunity(c, r)
            && !same(address, r.public.id)
            && (vote_ready(r) || challenge_ready(r))
    });
    // Resume only a still-eligible review of the same material. Other
    // checkpoints remain available in Your work and are revalidated on open.
    let resume = c.places().rev().find_map(|saved| {
        if c.work.iter().any(|(k, row)| {
            k.key() == saved.key.key()
                && row
                    .value
                    .as_ref()
                    .is_ok_and(|e| Uint256::hex(&e.snapshot.vote.commitment) != Ok(Uint256::ZERO))
        }) {
            return None;
        }
        candidates
            .iter()
            .copied()
            .find(|r| matching_review(saved, &p, r))
    });
    let mut options = candidates.into_iter();
    let next = if resume.is_some() {
        resume
    } else if extra_vote {
        // Prefer a needed vote over another extra vote. A challenge stays optional.
        options
            .clone()
            .find(|r| {
                vote_ready(r)
                    && below_floor(&r.public.case, r.personal.as_ref().map(|p| &p.snapshot))
            })
            .or_else(|| options.find(|r| challenge_ready(r)))
    } else {
        options.next()
    };
    if let Some((key, s, blocked)) = settlement.filter(|_| next.is_none() || restriction.is_some())
    {
        show_settlement(key, s, blocked);
        return;
    }
    if let Some(next) = next {
        let challenge = challenge_ready(next);
        let (heading, label) = if let Some(limit) = restriction {
            match limit {
                SendLimit::Pending => ("Read while confirmation is pending", "Read case"),
                SendLimit::History => ("Check saved requests before sending", "Read case"),
            }
        } else if resume.is_some() {
            ("Interrupted review", "Resume review")
        } else if challenge {
            ("Optional challenge", "Review outcome")
        } else if extra_vote {
            ("Another case needs votes", "Review case")
        } else {
            ("Next review", "Review case")
        };
        offer(
            "workspace-return",
            next.public.id,
            address,
            heading,
            &format!(
                "{} · {}",
                title(app, &next.public),
                closing(&next.public.case)
            ),
            label,
        );
    } else {
        update_offer("workspace-return", None);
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
    let effect = if !current {
        "Refresh this case for the latest decision and timing."
    } else if case.phase == 4 {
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
fn public_status(app: &App, r: &Reading) {
    let case = &r.case.case;
    let source = &r.case.source;
    let deadline = matches!(case.phase, 1 | 2 | 3 | 4).then_some(case.phase_deadline)
        .filter(|at| *at > 0 && (case.phase != 3 || case.outcome_seed_block == 0));
    let stale = app.controls.public_stale || app.controls.reading_only || document().hidden()
        || monitor::freshness(source.timestamp, wall(), deadline) != monitor::Status::Verified;
    outcome(case, source.number, !stale);
    let phase = public_phase(case.phase);
    text("case-state", &if stale { format!("Last checked · {phase}") } else { phase.into() });
    text("case-timing", &format!("Public evidence checked {}", moment(source.timestamp)));
    hidden("return-note", !stale);
    text("return-note", if stale { "Saved public view. Refresh for current status and timing." } else { "" });
    if stale && !app.controls.case_loading && !app.wallet.connected {
        hidden("resume-case", false);
        text("resume-case", "Refresh public case");
    }
}

fn public_case(app: &App) {
    let Some(r) = &app.controls.reading else {
        return;
    };
    hidden("case-content", false);
    public_status(app, r);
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

    text(
        "next-step",
        if app.wallet.connected {
            "Only public evidence is available. Retry to check your participation."
        } else if app.wallet.reconnect {
            "Reconnect on Chiado to check this account’s vote and deadlines."
        } else if [5, 6].contains(&r.case.case.phase) {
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
        "operator-route",
        "operator-section",
        "reveal-hold",
        "participation-links",
        "unlock-saved-vote",
    ] {
        hidden(id, true);
    }
    hidden("case-continue", false);
    text(
        "case-continue",
        if app.wallet.connected {
            "Retry account check"
        } else if app.wallet.reconnect {
            "Reconnect wallet"
        } else if [5, 6].contains(&r.case.case.phase) {
            "Check my vote"
        } else {
            if cfg!(feature = "isolated-moderator") {
                "Check my eligibility"
            } else {
                "Continue to participate"
            }
        },
    );
    hidden("load-review", app.controls.review_loading);
    let docs = element("review-documents");
    let first = element("review-first-slot");
    if docs.parent_element().is_none_or(|p| p.id() != first.id()) {
        let _ = first.append_child(&docs);
    }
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
// A frame can receive pointer events without retaining CSS hover.
// A layout change can also skip pointerout. Reconcile on the next movement.
pub(super) fn track_offer_pointer() {
    let mut previous: Option<web_sys::Element> = None;
    let track = Closure::<dyn FnMut(web_sys::Event)>::new(move |event: web_sys::Event| {
        let target = event.target().and_then(|t| t.dyn_into::<web_sys::Element>().ok());
        let pointing = matches!(event.type_().as_str(), "pointerover" | "pointermove");
        if pointing && previous == target {
            return;
        }
        if let Some(old) = previous.take() {
            let _ = old.remove_attribute("data-pointed");
        }
        if let Some(button) = target.filter(|b| {
            pointing && b.has_attribute("data-work-case")
                && b.matches("#workspace-alert button, #workspace-return button").unwrap_or(false)
        }) {
            let _ = button.set_attribute("data-pointed", "");
            previous = Some(button);
        }
    });
    for event in ["pointerover", "pointermove", "pointerout", "pointercancel"] {
        document()
            .add_event_listener_with_callback(event, track.as_ref().unchecked_ref())
            .unwrap();
    }
    track.forget();
}

pub(super) fn install(app: Rc<RefCell<App>>) {
    track_offer_pointer();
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
        if matches!(target.id().as_str(), "browse-public" | "jump-lookup") {
            event.prevent_default();
            let id = if target.id() == "browse-public" { "discovery-heading" } else { "case-id" };
            focus(id);
            element(id).scroll_into_view();
            return;
        }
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
                let maintenance = link.has_attribute("data-maintenance")
                    || copy.borrow().controls.journey.maintenance;
                copy.borrow_mut().controls.journey.maintenance = maintenance;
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
    fn continue_case(continuing: Rc<RefCell<App>>) {
        if continuing.borrow().busy {
            return;
        }
        continuing.borrow_mut().controls.journey.maintenance = false;
        continuing.borrow_mut().controls.journey.restore_backup = false;
        if !continuing.borrow().wallet.connected {
            open_support(&continuing, Support::Wallet);
            return;
        }
        if continuing.borrow().controls.selected.is_none() {
            let id = continuing
                .borrow()
                .controls
                .reading
                .as_ref()
                .map(|r| r.case.id);
            if let Some(id) = id {
                reopen_case(&continuing, id);
            }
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
            position::panel(&continuing.borrow().controls, "review-documents", true);
            focus("review-documents");
            return;
        }
        continuing.borrow_mut().controls.journey.reviewed = true;
        position::panel(&continuing.borrow().controls, "review-documents", false);
        if !continuing.borrow().vault.is_unlocked() {
            open_support(&continuing, Support::Recovery);
        } else {
            continuing.borrow_mut().controls.journey.support = None;
            render(&continuing.borrow());
            focus("decision-heading");
        }
    }
    let continuing = app.clone();
    let next = Closure::<dyn FnMut()>::new(move || continue_case(continuing.clone()));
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
    let close = Closure::<dyn FnMut(web_sys::Event)>::new(move |event: web_sys::Event| {
        if event
            .current_target()
            .and_then(|n| n.dyn_into::<web_sys::Element>().ok())
            .is_some_and(|n| n.id() == "dismiss-maintenance")
        {
            close_support(&closing);
            return;
        }
        let destination = {
            let a = closing.borrow();
            if a.busy || a.controls.pending.is_some() || !matches!(stake::pending(&a), Ok(None)) {
                stake::Return::Close
            } else {
                stake::destination(&a)
            }
        };
        close_support(&closing);
        match destination {
            stake::Return::Browse => {
                show(&closing, View::Home, true);
                focus("discovery-heading");
            }
            stake::Return::Retry => {
                let id = closing
                    .borrow()
                    .controls
                    .reading
                    .as_ref()
                    .map(|r| r.case.id);
                if closing.borrow().controls.selected.is_some() {
                    dispatch(closing.clone(), Command::RefreshSelected);
                } else if let Some(id) = id {
                    dispatch(closing.clone(), Command::Open(id));
                }
            }
            stake::Return::Review => {
                position::panel(&closing.borrow().controls, "review-documents", true);
                focus("review-documents");
            }
            stake::Return::Resume => {
                if element("case-continue").has_attribute("hidden") {
                    focus("next-heading");
                } else {
                    continue_case(closing.clone());
                }
            }
            stake::Return::Close => {}
        }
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
        super::visibility_changed(&copy);
    });
    document()
        .add_event_listener_with_callback("visibilitychange", back.as_ref().unchecked_ref())
        .unwrap();
    back.forget();
    let copy = app.clone();
    let tick = Closure::<dyn FnMut()>::new(move || {
        if document().hidden() {
            return;
        }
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
            reopen_case(&copy, id);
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
            reopen_case(&copy, id);
        }
    });
    element("receipt-return-case")
        .add_event_listener_with_callback("click", return_case.as_ref().unchecked_ref())
        .unwrap();
    return_case.forget();
    render(&app.borrow());
}
