//! Durable submission references, with fresh receipt and case checks on every open.
use super::*;
use crate::browser::{presentation as display, versioning};
use swarm_core::moderator::{CaseInfo, OutcomeRecovery, PairSchedule, SourceBlock};

#[derive(Clone)]
pub(super) struct Target {
    pub key: String,
    pub case_id: Option<String>,
}

// Both entry points carry the request identity, never a case number alone.
pub(super) fn bind_target(button: &Element, record: &Value) {
    button
        .set_attribute("data-publication", &recovery::identity(record))
        .unwrap();
    if let Some(id) = receipt::case_id(record) {
        button.set_attribute("data-verified-case", id).unwrap();
    } else {
        let _ = button.remove_attribute("data-verified-case");
    }
}

pub(super) fn title(draft: Option<&Draft>, record: &Value) -> Option<String> {
    draft
        .filter(|d| progress::matches(record, d))
        .and_then(draft_title)
}

fn draft_title(draft: &Draft) -> Option<String> {
    let metadata = serde_json::from_slice::<Value>(&draft.bytes).ok()?;
    metadata["title"].as_str().map(str::to_owned)
}

pub(super) fn validate(record: &Value) -> Result<()> {
    if let Some(hint) = record.get("caseHint").filter(|v| !v.is_null()) {
        if !history::submission(record) {
            return Err("INVALID_CASE_REFERENCE");
        }
        positive(as_str(hint)?)?;
    }
    if let Some(e) = record.get("caseEvidence").filter(|v| !v.is_null()) {
        if !history::submission(record)
            || ["failed", "cancelled", "rejected"].contains(&record["state"].as_str().unwrap_or(""))
            || e.as_object()
                .ok_or("INVALID_CASE_REFERENCE")?
                .keys()
                .any(|k| {
                    !["caseId", "transactionHash", "blockNumber", "blockHash"].contains(&k.as_str())
                })
            || !history::same_hex_bytes(&e["transactionHash"], &record["hash"], Some(32))
                && !history::same_hex_bytes(
                    &e["transactionHash"],
                    &record["resolution"]["hash"],
                    Some(32),
                )
        {
            return Err("INVALID_CASE_REFERENCE");
        }
        positive(as_str(&e["caseId"])?)?;
        if !history::same_hex_bytes(&e["blockHash"], &e["blockHash"], Some(32))
            || Uint256::hex(as_str(&e["blockHash"])?).map_err(|e| e.0)? == Uint256::ZERO
        {
            return Err("INVALID_CASE_REFERENCE");
        }
        crate::browser::transport::quantity(as_str(&e["blockNumber"])?)?;
    }
    Ok(())
}
pub(super) fn bind(a: &Rc<RefCell<App>>) -> std::result::Result<(), JsValue> {
    let state = a.clone();
    let handler = Closure::<dyn FnMut(web_sys::Event)>::new(move |event: web_sys::Event| {
        if state.borrow().busy {
            return;
        }
        let Some(button) = event.target().and_then(|e| e.dyn_into::<Element>().ok()) else {
            return;
        };
        let Some(key) = button.get_attribute("data-publication") else {
            return;
        };
        let case_id = button.get_attribute("data-verified-case");
        state.borrow_mut().publication_target = Some(Target { key, case_id });
        dispatch(state.clone(), Action::OpenPublication);
    });
    for id in ["publication-list", "view-submitted-publication"] {
        el(id).add_event_listener_with_callback("click", handler.as_ref().unchecked_ref())?;
    }
    handler.forget();
    Ok(())
}
// Invalidate the old display before lock acquisition, even if open() never runs.
pub(super) fn begin_open(a: &Rc<RefCell<App>>) {
    historical(a);
    let same = {
        let s = a.borrow();
        s.journey
            .publication
            .as_ref()
            .zip(s.publication_target.as_ref())
            .is_some_and(|(p, t)| {
                p.key.as_ref() == Some(&t.key) && t.case_id.as_ref() == Some(&p.id)
            })
    };
    if !same {
        journey::clear_publication(a);
    }
    text(
        "case",
        "Checking the selected submission. Current case evidence is unavailable.",
    );
}

pub(super) fn render(a: &Rc<RefCell<App>>) -> Result<()> {
    use presentation::{append, pager, request_button};
    let (p, who, _) = context(a)?;
    let records = journal(a).load_current(&p, &who)?;
    let list = el("publication-list");
    let expanded = list
        .query_selector_all("details[open][data-saved-key]")
        .unwrap();
    let open_keys: std::collections::BTreeSet<_> = (0..expanded.length())
        .filter_map(|i| {
            expanded
                .item(i)?
                .dyn_into::<Element>()
                .ok()?
                .get_attribute("data-saved-key")
        })
        .collect();
    list.set_text_content(None);
    let draft = a.borrow().draft.clone();
    let submissions: Vec<_> = records
        .iter()
        .rev()
        .filter(|r| history::submission(r))
        .collect();
    let pages = submissions.len().div_ceil(ledger::PAGE).max(1);
    let current = a.borrow().publication_page.min(pages - 1);
    a.borrow_mut().publication_page = current;
    journey::hidden("publication-pagination", pages <= 1);
    let busy = a.borrow().busy;
    pager("publication", current, pages, busy);
    let page = submissions
        .chunks(ledger::PAGE)
        .nth(current)
        .unwrap_or_default();
    for &r in page {
        let card = doc().create_element("article").unwrap();
        card.set_class_name("request-card");
        let state = receipt::Submission::from_record(r);
        let removal = r["action"] == "remove";
        let check = a.borrow().receipt_checks.status(r);
        let historical = a.borrow().receipt_checks.historical(r);
        let name = title(draft.as_ref(), r);
        append(&card, "h3", &state.heading(removal, name.as_deref()))?;
        let hash = receipt::submission_hash(r);
        let message = if let Some(reason) = state.explanation() {
            reason.to_owned()
        } else if let Some(check) = check {
            check.message()
        } else if let Some(problem) = historical {
            problem.message().to_owned()
        } else if matches!(state, receipt::Submission::Verified(_)) {
            card.set_class_name("request-card verified-submission");
            if removal {
                "Removal submission verified. Open the case to check its effect on the index."
            } else {
                "Submission verified. View the case for the moderation outcome and current listing."
            }
            .to_owned()
        } else if let Some(hint) = r["caseHint"].as_str() {
            format!("Imported hint: Case {hint}. Verify the receipt before relying on this number.")
        } else if hash.is_none() {
            "No transaction hash saved. Check wallet activity and recover this request before paying again.".into()
        } else {
            "Check the saved payment to verify the case. This will not resend it.".into()
        };
        append(&card, "p", &message)?;
        let field = |key: &str| r["intent"][key].as_str().unwrap_or("");
        if removal {
            let target = format!(
                "Removal target: {} / Case {}",
                field("targetModeration"),
                field("targetCaseId")
            );
            append(&card, "p", &target)?;
        }
        if let Some(label) = state.action().filter(|_| hash.is_some()) {
            let checking = check == Some(receipt::Status::Checking);
            let label = if checking {
                "Checking payment…"
            } else if historical.is_some() {
                "Recheck receipt and view case"
            } else {
                &label
            };
            let button = append(&card, "button", label)?;
            button.set_attribute("type", "button").unwrap();
            bind_target(&button, r);
            if busy || checking {
                button.set_attribute("disabled", "").unwrap();
            }
        }
        let key = recovery::identity(r);
        let refs = append(&card, "details", "")?;
        refs.set_attribute("data-saved-key", &key).unwrap();
        if open_keys.contains(&key) {
            refs.set_attribute("open", "").unwrap();
        }
        let transaction = if historical.is_some() {
            "Saved case transaction"
        } else if receipt::case_id(r).is_some() {
            "Verified case transaction"
        } else {
            "Transaction to check"
        };
        let body = format!(
            "Content: {}\nMetadata: {}\n{transaction}: {}",
            field("contentHash"),
            field("metaHash"),
            hash.unwrap_or("No hash returned")
        );
        append(&refs, "summary", "Saved publication references")?;
        append(&refs, "pre", &body)?;
        if !history::resolved(r) {
            request_button(&card, &key, "Recover this saved submission", busy)?
                .set_class_name("secondary");
        }
        list.append_child(&card).unwrap();
    }
    let empty = "No saved submissions for this account and deployment.";
    text(
        "publication-list-note",
        if page.is_empty() { empty } else { "" },
    );
    let number = current + 1;
    text("publication-page", &format!("Page {number} of {pages}"));
    Ok(())
}
pub(super) fn historical(a: &Rc<RefCell<App>>) {
    journey::hidden("case-tally", true);
    let mut state = a.borrow_mut();
    state.refund_ready = false;
    if let Some(publication) = state.journey.publication.as_mut() {
        publication.verified = false;
    }
}

// Called under the existing journal lock by both opening and polling.
async fn submission(a: &Rc<RefCell<App>>, target: &Target) -> Result<(Uint256, Value)> {
    let (p, who, epoch) = context(a)?;
    let records = journal(a).load_current(&p, &who)?;
    let row = records
        .iter()
        .find(|r| recovery::identity(r) == target.key && history::submission(r))
        .ok_or("SAVED_REQUEST_NOT_FOUND")?;
    let hash = receipt::submission_hash(row).ok_or("INVALID_RECEIPT_HASH")?;
    let expected = target.case_id.as_deref();
    let key = Some(target.key.clone());
    let outcome = recovery::check_for(a, hash.into(), key, false, expected).await?;
    active(a, epoch)?;
    if outcome.pending {
        return Err("SUBMISSION_NOT_VERIFIED");
    }
    Ok((
        outcome.submission.ok_or("SUBMISSION_NOT_CREATED")?,
        row["intent"].clone(),
    ))
}

pub(super) async fn refresh_background(
    a: &Rc<RefCell<App>>,
    id: Uint256,
    key: Option<String>,
    owner: journey::ReadOwner,
) -> Result<()> {
    if !owner.current(a) {
        return Err("CONTEXT_CHANGED");
    }
    let saved = if let Some(key) = key {
        let target = Target {
            key: key.clone(),
            case_id: Some(id.to_decimal()),
        };
        let (actual, intent) = history::with_lock(a, move |state| {
            let target = target.clone();
            async move {
                if !owner.current(&state) {
                    return Err("CONTEXT_CHANGED");
                }
                submission(&state, &target).await
            }
        })
        .await?;
        if actual != id {
            return Err("PUBLICATION_RECEIPT_CHANGED");
        }
        Some((key, intent))
    } else {
        None
    };
    read_case(a, id, saved, Some(owner)).await
}

pub(super) async fn open(a: &Rc<RefCell<App>>) -> Result<()> {
    let target = a
        .borrow()
        .publication_target
        .clone()
        .ok_or("SAVED_REQUEST_NOT_FOUND")?;
    let (id, intent) = submission(a, &target).await?;
    text(
        "read-label",
        &format!("Case {id} · Receipt verified. Checking moderation and current listings."),
    );
    read_case(a, id, Some((target.key, intent)), None).await
}
pub(super) fn claim(intent: &Value) -> Result<String> {
    swarm_core::search::pair_hash(
        as_str(&intent["contentHash"])?,
        as_str(&intent["metaHash"])?,
    )
    .map_err(|_| "INVALID_INTENT")
}
pub(super) fn matches(case: &CaseInfo, topics: &[String], intent: &Value, who: &str) -> bool {
    let Some(expected) = intent["topics"].as_array() else {
        return false;
    };
    (if removal::is_intent(intent) {
        case.action_type == 1
            && intent["targetCaseId"]
                .as_str()
                .and_then(|v| Uint256::decimal(v).ok())
                == Some(case.target_case_id)
    } else {
        case.action_type == 0 && case.target_case_id == Uint256::ZERO
    }) && case.submitter.eq_ignore_ascii_case(who)
        && claim(intent).is_ok_and(|key| key == case.claim_key)
        && case.content_hash == intent["contentHash"]
        && case.meta_hash == intent["metaHash"]
        && case.topic_count as usize == expected.len()
        && (1..=5).contains(&expected.len())
        && topics.len() == 5
        && expected
            .iter()
            .enumerate()
            .all(|(i, v)| v.as_str() == Some(topics[i].as_str()))
        && topics[expected.len()..]
            .iter()
            .all(|s| Uint256::hex(s).is_ok_and(|v| v == Uint256::ZERO))
}

fn stage(
    c: &CaseInfo,
    schedule: &PairSchedule,
    source: &SourceBlock,
    recovery: Option<&OutcomeRecovery>,
    refund: Option<&str>,
) -> (&'static str, Option<u64>, String) {
    let now = source.timestamp;
    let end = c.phase_deadline;
    let empty_a = c.phase == 1 && c.challenges == 0 && c.commits_a == 0;
    let ongoing = "Moderation is ongoing. Refresh this submission instead of paying again.";
    let open = |label, end| (label, Some(end), ongoing.to_owned());
    let closed = |label, advice: &str| (label, None, advice.to_owned());
    let (phase, deadline, mut next) = match c.phase {
        1 if now < schedule.deadline_a => open("In moderation · voting", schedule.deadline_a),
        1 | 2 if !empty_a && now < schedule.deadline_b => {
            open("In moderation · voting", schedule.deadline_b)
        }
        1 | 2 => closed(
            "Commit windows closed",
            "Refresh to check for case progress.",
        ),
        3 if c.outcome_seed_block != 0 => {
            let action = match recovery {
                Some(r) => display::draw_guidance(c, source.number, r),
                None => "Could not verify draw recovery or expiry. Refresh the evidence.".into(),
            };
            (
                "Awaiting outcome draw",
                None,
                format!("{action} No new submission fee is needed."),
            )
        }
        3 if now < end => open("In moderation · votes being revealed", end),
        3 => closed(
            "Reveal period ended",
            "Anyone can submit a transaction to close reveals. No need to resubmit.",
        ),
        4 if now < end => open("Preliminary outcome · challenge phase", end),
        4 => closed(
            "Preliminary outcome · challenge period ended",
            "Anyone can submit a transaction to finalize the outcome.",
        ),
        5 => closed(
            "Finalized moderation outcome",
            "The outcome is final. Later approvals or removals can change current listings.",
        ),
        6 => closed(
            "Unresolved · no final moderation outcome",
            "No submission refund remains owed at this read.",
        ),
        _ => closed("Unsupported case phase", "Refresh the evidence."),
    };
    if let Some(amount) = refund {
        let recipient = if c.action_type == 1 {
            "removal requester"
        } else {
            "listing submitter"
        };
        next = format!("Refund owed at this read: {amount}. Anyone can trigger payment to the {recipient} ({}). A later request needs a fresh check.", c.submitter);
    }
    (phase, deadline, next)
}

// A finalized result can still be reorganized. Keep the original block pin
// for this publication only, independently of current membership and refunds.
pub(super) struct Tally {
    source: SourceBlock,
    epoch: u64,
    account: String,
    case: CaseInfo,
    target: Option<String>,
    recovery: Option<OutcomeRecovery>,
}

pub(super) async fn read_case(
    a: &Rc<RefCell<App>>,
    id: Uint256,
    saved: Option<(String, Value)>,
    owner: Option<journey::ReadOwner>,
) -> Result<()> {
    use display::moment as time;
    let (key, expected) = saved.unzip();
    if owner.is_some_and(|owner| !owner.current(a)) {
        return Err("CONTEXT_CHANGED");
    }
    historical(a);
    let case_id = id.to_decimal();
    if a.borrow()
        .journey
        .publication
        .as_ref()
        .is_none_or(|p| p.id != case_id || p.key != key)
    {
        journey::clear_publication(a);
    } else {
        text(
            "publication-current-source",
            "Updating. The displayed result is from the previous successful check.",
        );
    }
    text("case", "Reading current case evidence…");
    let (p, who, epoch) = context(a)?;
    let ctx = io::begin(&p).await?;
    active(a, epoch)?;
    let io::CaseRead {
        case,
        owed,
        topics,
        target,
        schedule,
    } = io::case(&p, &ctx, id).await?;
    if let Some(intent) = &expected {
        if !matches(&case, &topics, intent, &who) {
            return Err("SUBMISSION_MISMATCH");
        }
        removal::verify_target(target.as_deref(), intent)?;
    }
    let schedule = match schedule {
        Some(schedule) => schedule,
        None => io::schedule(&p, &ctx, id).await?,
    };
    let target_contract = (case.action_type == 1)
        .then(|| target.unwrap_or_else(|| p.deployment.moderation.address.clone()));
    let approval = target_contract
        .as_deref()
        .map(|addr| (addr, case.target_case_id));
    let (listed, owned) = io::membership(&p, &ctx, &case, &topics, approval).await?;
    let recovery = versioning::recovery(&p, &ctx, id, &case).await;
    active(a, epoch)?;
    let source = crate::browser::transport::parse_block(&ctx.source)?;
    let node = el("case-tally");
    let prior = a
        .borrow()
        .journey
        .publication
        .as_ref()
        .and_then(|v| v.tally.as_ref())
        .filter(|t| {
            t.epoch == epoch
                && t.account == who
                && t.case == case
                && t.target == target_contract
                && t.recovery == recovery
        })
        .map(|t| t.source.clone());
    let mut pin = None;
    if let Some(old) = prior.filter(|_| !node.has_attribute("data-retry")) {
        if old == source
            || (old.number < source.number
                && versioning::canonical(&p, &old).await.unwrap_or(false))
        {
            pin = Some(old);
        }
    }
    io::finish(&p, &ctx).await?;
    wallet::check(p.deployment.chain_id, &who).await?;
    active(a, epoch)?;
    let now = source.timestamp;
    let height = source.number;
    let has_refund = owed != Uint256::ZERO;
    let refund = crate::browser::token_amounts::describe(owed, p.display.as_ref());
    let due = has_refund.then_some(refund.as_str());
    let (phase, deadline, next) = stage(&case, &schedule, &source, recovery.as_ref(), due);
    let when = deadline
        .map(|d| {
            format!(
                "\nPhase deadline: {} ({} remaining at this read)",
                time(d),
                display::duration(d.saturating_sub(now))
            )
        })
        .unwrap_or_default();
    let decision = if case.preliminary == 0 {
        "No outcome drawn"
    } else {
        display::choice(case.action_type, case.preliminary)
    };
    let history = match recovery.as_ref() {
        Some(r) if r.expired && case.challenges == 0 => "\nThe initial draw expired and the case became unresolved.",
        Some(r) if r.expired => "\nThe last completed outcome became final after draw expiry. Ordinary settlement follows that fallback. It does not prove responsibility for the failed draw.",
        _ => "",
    };
    let completed = if [5, 6].contains(&case.phase) && case.finalized_at != 0 {
        format!("\nModeration completed: {}.", time(case.finalized_at))
    } else {
        String::new()
    };
    let balance = if has_refund {
        String::new()
    } else {
        format!("Refund owed: {refund}. Recipient {}.\n", case.submitter)
    };
    let target_note = target_contract.as_ref().map(|target| {
        let ownership = if p.deployment.persistent.is_some() {
            format!(" Still listed under target: {}. Under another approval: {}.", owned.len(), listed - owned.len())
        } else { String::new() };
        format!("\nRemoval target: {target} / Case {}.{ownership} Current membership is not a count of rows deleted by this removal.",case.target_case_id)
    }).unwrap_or_default();
    let membership = format!(
        "Listed topics: {listed} of {} submitted topics.{target_note}",
        case.topic_count
    );
    let checked = format!(
        "Checked at block {height} · {}. Refresh for current status.",
        time(now)
    );
    let outcome = match case.phase {
        5 => "Final",
        4 => "Preliminary",
        _ => "No final",
    };
    let body = format!("Case {id}\n{}\n{phase}{when}{history}{completed}\n{outcome} outcome: {decision}\n{membership}\n{balance}{next}\n{checked}\nContent: {}\nMetadata: {}",
        display::question(&case), case.content_hash, case.meta_hash);
    if owner.is_some_and(|owner| !owner.current(a)) {
        return Err("CONTEXT_CHANGED");
    }
    let title = a
        .borrow()
        .draft
        .as_ref()
        .filter(|d| {
            case.action_type == 0
                && d.meta_hash == case.meta_hash
                && d.content_hash == case.content_hash
        })
        .and_then(draft_title);
    if pin.is_none() {
        display::clear_tally(&node);
    }
    let pin = pin.unwrap_or(source);
    display::tally(
        node,
        &p,
        id,
        &case,
        &pin,
        target_contract.as_deref(),
        recovery.as_ref(),
    );
    journey::hidden("case-tally", false);
    let tally = (case.phase == 5
        && case.challenges > 0
        && (case.reveals_a != 0 || case.reveals_b != 0)
        && !recovery.as_ref().is_some_and(OutcomeRecovery::cached)
        && swarm_core::versioning::is_chiado_dec18(&p.deployment))
    .then(|| Tally {
        source: pin,
        epoch,
        account: who,
        case: case.clone(),
        target: target_contract,
        recovery,
    });
    a.borrow_mut().journey.publication = Some(journey::Publication {
        tally,
        key,
        id: case_id.clone(),
        title,
        phase: if matches!(case.phase, 4 | 5) {
            format!("{phase}: {decision}")
        } else {
            phase.to_owned()
        },
        membership,
        next,
        source: checked,
        refund: has_refund,
        verified: true,
    });
    if owner.is_none() {
        input("caseid").set_value(&case_id);
    }
    a.borrow_mut().refund_ready = has_refund;
    text("case", &body);
    if expected.is_some() {
        text(
            "publication-feedback",
            "Current case, membership and refund checked. No transaction was requested.",
        );
    }
    Ok(())
}
