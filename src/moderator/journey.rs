//! Workspaces and elapsed-time hints. None of this state authorizes disclosure.
use super::*;
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum View {
    #[default]
    Work,
    Browse,
    Case,
    Recovery,
    Stake,
    Source,
    Records,
    Operator,
}
impl View {
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Work => "work",
            Self::Browse => "browse",
            Self::Case => "case",
            Self::Recovery => "recovery",
            Self::Stake => "stake",
            Self::Source => "source",
            Self::Records => "records",
            Self::Operator => "operator",
        }
    }
    fn heading(self) -> &'static str {
        match self {
            Self::Work => "work-heading",
            Self::Browse => "browse-heading",
            Self::Case => "case-title",
            Self::Recovery => "recovery-heading",
            Self::Stake => "stake-heading",
            Self::Source => "source-heading",
            Self::Records => "records-heading",
            Self::Operator => "operator-heading",
        }
    }
    fn parse(value: &str) -> Option<Self> {
        Some(match value {
            "work" => Self::Work,
            "browse" => Self::Browse,
            "case" => Self::Case,
            "recovery" => Self::Recovery,
            "stake" => Self::Stake,
            "source" => Self::Source,
            "records" => Self::Records,
            "operator" => Self::Operator,
            _ => return None,
        })
    }
}
#[derive(Default)]
pub(super) struct State {
    pub view: View,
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
    let mut parent = e.parent_element();
    while let Some(node) = parent {
        if node.tag_name() == "DETAILS" {
            let _ = node.set_attribute("open", "");
        }
        parent = node.parent_element();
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
        a.controls.journey.view = view;
        if user {
            a.controls.journey.revision = a.controls.journey.revision.wrapping_add(1);
        }
    }
    let _ = element("account-menu").remove_attribute("open");
    render(&app.borrow());
    super::presentation_state(&app.borrow());
    focus(view.heading());
    if user && app.borrow().wallet.connected && !app.borrow().busy {
        match view {
            View::Work => dispatch(app.clone(), Command::Work(false)),
            View::Browse => dispatch(app.clone(), Command::Page(false)),
            View::Stake => dispatch(app.clone(), Command::ReadStake),
            _ => {}
        }
    }
}
pub(super) fn now() -> Option<f64> {
    web_sys::window()?
        .performance()
        .map(|p| p.now())
        .filter(|n| n.is_finite())
}
pub(super) fn render(app: &App) {
    let j = &app.controls.journey;
    hidden(
        "stale-case",
        !matches!(j.view, View::Case | View::Operator)
            || app.controls.selected.is_none()
            || app.controls.case_current,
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
            "An action is in progress. You can look at another workspace; action controls stay locked until it finishes."
        } else {
            ""
        },
    );
    hidden("activity", !app.busy);
    text("pending-context", j.operation.as_deref().unwrap_or(""));
    hidden("pending-context", j.operation.is_none() || !app.busy);
    let context = app
        .profile
        .as_ref()
        .map(|p| {
            format!(
                "Chain {} · Account {} · Moderation {}",
                p.deployment.chain_id,
                app.wallet.account.as_deref().unwrap_or("not connected"),
                p.deployment.moderation.address
            )
        })
        .unwrap_or_else(|| {
            "Choose a source and connect your intended account to read work.".into()
        });
    text("case-context", &context);
    text(
        "moderator-context",
        &app.profile
            .as_ref()
            .map(|p| {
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
    hidden("work-setup", app.wallet.connected);
    hidden("work-connected", !app.wallet.connected);
    let tx = app
        .controls
        .last_transaction
        .as_ref()
        .filter(|tx| tx.hash.eq_ignore_ascii_case(&input("receipt-hash").value()));
    hidden("receipt-return-stake", !tx.is_some_and(|tx| tx.stake));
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
    hidden("challenge-section", e.is_none());
    hidden("case-content", e.is_none());
    hidden("case-empty", e.is_some() || last.is_some());
    hidden(
        "resume-case",
        j.follow_case.is_none() || !app.wallet.connected,
    );
    text(
        "case-title",
        &e.map(|e| format!("Case {}", e.snapshot.case_id))
            .or_else(|| j.follow_case.map(|id| format!("Case {id} · follow-up")))
            .unwrap_or_else(|| "Case workspace".into()),
    );
    removal_status(app, e);
    if let Some(e) = e {
        let s = &e.snapshot;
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
        let recorded = Uint256::hex(&s.vote.commitment).is_ok_and(|n| n != Uint256::ZERO);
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
                text("case-timing", "Voting timing is not currently verified. Keep your saved vote; this page will retry the read.");
            } else if let Some(schedule) = &e.reveal_schedule {
                if s.case.phase == 2 && s.case.commits_b >= 3 {
                    text("case-timing", &format!("Reveal opens {}. Its deadline is fixed at {}. Missing it can freeze your stake.", moment(schedule.opens_at), moment(schedule.deadline)));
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
                    text("case-timing", &format!("Check back by {}: reveal may open from then as voting finishes. Once it opens, you have {} to reveal; missing it can freeze your stake. This page watches for changes while open.", moment(earliest), view::duration(schedule.deadline.saturating_sub(schedule.opens_at))));
                }
            } else if !initial_a_below_floor(s) {
                text("case-timing", &format!("Vote recorded. Current voting deadline: {}. Reveal timing is not yet verified; this page checks for updates. Older deployments can still need operator advancement.", moment(if s.case.phase == 1 && s.initial_committee_floor.minimum().is_some_and(|floor| Uint256::from_u64(s.case.commits_a.into()) < floor) { s.schedule.deadline_a } else { s.schedule.deadline_b })));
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
        let host = element(if j.view == View::Case && prepare {
            "commit-backup-slot"
        } else {
            "backup-home"
        });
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
            "backup-controls",
            j.view == View::Case && (saved.is_err() || !app.vault.is_unlocked()),
        );
        let editing = app.controls.changing.as_ref().is_some_and(|old| {
            saved.as_ref().is_ok_and(|v| v == old) && app.vault.can_correct(old)
        });
        hidden("prepare-controls", !prepare || saved.is_ok());
        hidden("commit-controls", !prepare || editing);
        hidden(
            "reveal-controls",
            !app.controls.case_current
                || !recorded
                || s.vote.settled
                || s.vote.revealed != 0
                || s.vote.round != s.case.challenges
                || ![1, 2].contains(&s.vote.committee),
        );
        hidden("settlement-controls", !actions.allowed(Action::Claim));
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
            !(actions.allowed(Action::Commit) && !app.vault.is_unlocked()
                || recorded
                    && !s.vote.settled
                    && s.vote.revealed == 0
                    && (!app.vault.is_unlocked() || local_record(app, e).is_err())),
        );
        text(
            "unlock-saved-vote",
            if app.vault.is_unlocked() {
                "Open saved-vote recovery"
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

        text("settlement-summary", "Claim any reward and settle this vote. Settlement releases its stake obligation and applies any freeze due under the result.");
        text(
            "selection-details",
            &e.eligibility_schedule
                .as_ref()
                .map(|v| {
                    format!(
                        "Required zero bits: {}. Threshold locked: {}. Next widening: {}.",
                        v.bits, v.locked, v.next_widen_at
                    )
                })
                .unwrap_or_else(|| {
                    "No current selection detail supplied by this deployment.".into()
                }),
        );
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
            text("next-step", "Fresh case evidence is unavailable. Refresh before continuing; your reviewed documents and saved recovery are retained.");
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
                text("removal-membership", "Current topic ownership could not be checked. This does not cancel the case or a recorded vote.");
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
        text("removal-membership", &format!("Current topics: {owned} under the target approval; {other} under other approvals; {absent} not listed. Checked at block {}, {}.", e.snapshot.source.number, moment(e.snapshot.source.timestamp)));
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
                    if let Some(node) = document().get_element_by_id(&format!("work-time-{id}")) {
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
    if app.controls.case_current && case_actions(&e.snapshot, e.eligibility).allowed(Action::Reveal)
    {
        let wall = js_sys::Date::now() / 1000.0;
        if wall.is_finite() && wall >= 0.0 {
            let remaining = e.snapshot.case.phase_deadline.saturating_sub(wall as u64);
            text(
                "next-step",
                &if remaining == 0 {
                    "The countdown has ended. Checking the chain for current availability.".into()
                } else {
                    format!(
                        "Your reveal is due in {} min (device-time estimate). {}",
                        remaining.div_ceil(60),
                        if app.vault.is_unlocked() {
                            "Reveal your saved vote before the deadline."
                        } else {
                            "Unlock your saved vote to continue."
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
    rows.sort_by_key(|(id, result)| {
        result
            .as_ref()
            .map(|e| (view::work_order(&e.snapshot, e.eligibility), *id))
            .unwrap_or(((1, 0), *id))
    });
    let list = element("work-list");
    list.set_text_content(None);
    let mut group = None;
    for (id, result) in rows {
        let rank = result
            .as_ref()
            .map(|e| view::work_order(&e.snapshot, e.eligibility).0)
            .unwrap_or(1);
        if group != Some(rank) {
            let h = document()
                .create_element("h3")
                .map_err(|_| "DOM_UNAVAILABLE")?;
            h.set_text_content(Some(match rank {
                0 => "Your actions due",
                1 => "Blocked or could not be checked",
                2 => "Waiting for case progress",
                3 => "Optional voting opportunities",
                4 => "Other known cases",
                _ => "Settled votes",
            }));
            list.append_child(&h).unwrap();
            group = Some(rank);
        }
        let article = document()
            .create_element("article")
            .map_err(|_| "DOM_UNAVAILABLE")?;
        article.set_class_name("work-card");
        article.set_id(&format!("work-card-{id}"));
        card_heading(&article, *id, result.as_ref().ok());
        card_text(
            &article,
            "span",
            "badge",
            match rank {
                0 => "Action due",
                1 => "Needs attention",
                2 => "Waiting",
                3 => "Eligible to vote",
                4 => "Other work",
                _ => "Settled",
            },
        );
        match result {
            Ok(e) => {
                card_text(
                    &article,
                    "p",
                    "card-summary",
                    &view::question(&e.snapshot.case),
                );
                let guidance = view::eligibility_guidance(
                    &e.snapshot,
                    e.eligibility_schedule.as_ref(),
                    e.stake_established,
                )
                .map(|v| format!("{} {v}", view::own_duty(&e.snapshot, e.eligibility)))
                .unwrap_or_else(|| view::own_duty(&e.snapshot, e.eligibility).into());
                card_text(&article, "p", "hint", &guidance);
                let timing = view::deadline(&e.snapshot)
                    .map(|(label, n)| format!("{label}: {} · ", moment(n)))
                    .unwrap_or_default();
                card_text(
                    &article,
                    "p",
                    "meta",
                    &format!("{timing}Block {}", e.snapshot.source.number),
                );
                if let Some(meta) = article.last_element_child() {
                    meta.set_id(&format!("work-time-{id}"));
                }
            }
            Err(code) => card_text(
                &article,
                "p",
                "callout error",
                &format!("Could not check this case. {}", view::error(code)),
            ),
        }
        let button = document().create_element("button").unwrap();
        button.set_attribute("type", "button").unwrap();
        button
            .set_attribute("data-work-case", &id.to_decimal())
            .unwrap();
        if app.busy {
            button.set_attribute("disabled", "").unwrap();
        }
        button.set_text_content(Some(&format!("Open Case {id}")));
        article.append_child(&button).unwrap();
        list.append_child(&article).unwrap();
    }
    Ok(())
}
pub(super) fn browse_rows(cases: &[CaseEvidence]) {
    let list = element("browse-list");
    list.set_text_content(None);
    for e in cases {
        let article = document().create_element("article").unwrap();
        article.set_class_name("work-card");
        article.set_id(&format!("browse-card-{}", e.snapshot.case_id));
        card_heading(&article, e.snapshot.case_id, Some(e));
        let actions = case_actions(&e.snapshot, e.eligibility);
        let status = if actions.allowed(Action::Commit) {
            "Eligible to vote"
        } else if committee_at(&e.snapshot).is_none() {
            "Not accepting commitments"
        } else if Uint256::hex(&e.snapshot.vote.commitment).is_ok_and(|v| v != Uint256::ZERO) {
            "Already participating in this case"
        } else if !e.snapshot.moderator.staked {
            "Stake required"
        } else if e.snapshot.moderator.frozen_until > e.snapshot.source.timestamp {
            "Stake currently frozen"
        } else if e.eligibility == Eligibility::NotSelected {
            "Not eligible at this read"
        } else {
            "Eligibility unavailable at this read"
        };
        card_text(&article, "span", "badge", status);
        card_text(
            &article,
            "p",
            "card-summary",
            &view::question(&e.snapshot.case),
        );
        card_text(
            &article,
            "p",
            "hint",
            &view::eligibility_guidance(
                &e.snapshot,
                e.eligibility_schedule.as_ref(),
                e.stake_established,
            )
            .unwrap_or_else(|| {
                if committee_at(&e.snapshot).is_some() {
                    "Selection timing is unavailable. Open the case to refresh eligibility.".into()
                } else {
                    view::own_duty(&e.snapshot, e.eligibility).into()
                }
            }),
        );
        card_text(
            &article,
            "p",
            "meta",
            &format!(
                "{}Observed block {}",
                view::deadline(&e.snapshot)
                    .map(|(label, at)| format!("{label}: {}. ", moment(at)))
                    .unwrap_or_default(),
                e.snapshot.source.number
            ),
        );
        let button = document().create_element("button").unwrap();
        button
            .set_attribute("data-work-case", &e.snapshot.case_id.to_decimal())
            .unwrap();
        button.set_attribute("disabled", "").unwrap();
        button.set_text_content(Some(&format!("Open Case {}", e.snapshot.case_id)));
        article.append_child(&button).unwrap();
        list.append_child(&article).unwrap();
    }
}
pub(super) fn update_card(e: &CaseEvidence, view: View) {
    let prefix = if view == View::Work { "work" } else { "browse" };
    let Some(card) = document().get_element_by_id(&format!("{prefix}-card-{}", e.snapshot.case_id))
    else {
        return;
    };
    if let Ok(Some(badge)) = card.query_selector(".card-heading .badge") {
        badge.set_text_content(Some(view::phase_label(&e.snapshot)));
    }
    if let Ok(Some(badge)) = card.query_selector(":scope > .badge") {
        let actions = case_actions(&e.snapshot, e.eligibility);
        badge.set_text_content(Some(if actions.allowed(Action::Reveal) {
            "Reveal due"
        } else if actions.allowed(Action::Claim) {
            "Ready to claim / settle"
        } else if actions.allowed(Action::Commit) {
            "Eligible to vote"
        } else if actions.allowed(Action::Challenge) {
            "Challenge available"
        } else {
            "No action available now"
        }));
    }
    if let Ok(Some(hint)) = card.query_selector("p.hint") {
        let duty = view::own_duty(&e.snapshot, e.eligibility);
        let guidance = if view == View::Browse {
            view::eligibility_guidance(
                &e.snapshot,
                e.eligibility_schedule.as_ref(),
                e.stake_established,
            )
            .map(|timing| format!("{duty} {timing}"))
            .unwrap_or_else(|| duty.into())
        } else {
            duty.into()
        };
        hint.set_text_content(Some(&guidance));
    }
    if let Ok(Some(time)) = card.query_selector(".meta") {
        time.set_text_content(Some(
            &view::deadline(&e.snapshot)
                .map(|(label, at)| format!("{label}: {}", moment(at)))
                .unwrap_or_else(|| "No current voting deadline.".into()),
        ));
    }
}
pub(super) fn card_unavailable(id: Uint256, view: View) {
    let prefix = if view == View::Work { "work" } else { "browse" };
    if let Some(card) = document().get_element_by_id(&format!("{prefix}-card-{id}")) {
        if let Ok(Some(badge)) = card.query_selector(":scope > .badge") {
            badge.set_text_content(Some("Could not update"));
        }
        if let Ok(Some(phase)) = card.query_selector(".card-heading .badge") {
            phase.set_text_content(Some("Previous state"));
        }
        if let Ok(Some(hint)) = card.query_selector("p.hint") {
            hint.set_text_content(Some(
                "Could not update this case. Retrying while this page is open.",
            ));
        }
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
        let field = if returning.borrow().vault.is_unlocked() {
            "backup-file"
        } else {
            "vault-password"
        };
        show(&returning, View::Recovery, true);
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
    });
    element("app")
        .add_event_listener_with_callback("click", handler.as_ref().unchecked_ref())
        .unwrap();
    handler.forget();
    let copy = app.clone();
    let back = Closure::<dyn FnMut(web_sys::Event)>::new(move |_| {
        if document().hidden() {
            return;
        }
        copy.borrow_mut().controls.journey.returned = true;
        elapsed(&copy.borrow());
        super::poll_visible(&copy);
        text(
            "reveal-result",
            "Reveal repeats both safety checks before sending. This page is updating chain status.",
        );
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
