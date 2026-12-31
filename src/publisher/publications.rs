//! Durable submission references, with fresh receipt and case checks on every open.
use super::*;
use swarm_core::moderator::{decode_outcome_recovery, CaseInfo, OutcomeRecovery, PairSchedule};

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
    let draft = draft.filter(|d| progress::matches(record, d))?;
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
    el("publication-list")
        .add_event_listener_with_callback("click", handler.as_ref().unchecked_ref())?;
    el("view-submitted-publication")
        .add_event_listener_with_callback("click", handler.as_ref().unchecked_ref())?;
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
    let mut count = 0;
    let submissions = records
        .iter()
        .rev()
        .filter(|r| history::submission(r))
        .collect::<Vec<_>>();
    let pages = submissions.len().div_ceil(ledger::PAGE).max(1);
    let current = a.borrow().publication_page.min(pages - 1);
    a.borrow_mut().publication_page = current;
    journey::hidden("publication-pagination", pages <= 1);
    for (id, on) in [
        ("publicationprev", current > 0),
        ("publicationnext", current + 1 < pages),
    ] {
        if on && !a.borrow().busy {
            el(id).remove_attribute("disabled").unwrap();
        } else {
            el(id).set_attribute("disabled", "").unwrap();
        }
    }
    for r in submissions
        .into_iter()
        .skip(current * ledger::PAGE)
        .take(ledger::PAGE)
    {
        count += 1;
        let card = doc().create_element("article").unwrap();
        card.set_class_name("request-card");
        let heading = doc().create_element("h3").unwrap();
        let state = receipt::Submission::from_record(r);
        let removal = r["action"] == "remove";
        let check = a.borrow().receipt_checks.status(r);
        let historical = a.borrow().receipt_checks.historical(r);
        let name = title(draft.as_ref(), r);
        heading.set_text_content(Some(&state.heading(removal, name.as_deref())));
        card.append_child(&heading).unwrap();
        let status = doc().create_element("p").unwrap();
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
        } else if receipt::submission_hash(r).is_none() {
            "No transaction hash saved. Check wallet activity and recover this request before paying again.".into()
        } else {
            "Check the saved payment to verify the case. This will not resend it.".into()
        };
        status.set_text_content(Some(&message));
        card.append_child(&status).unwrap();
        let refs = doc().create_element("details").unwrap();
        let saved_key = recovery::identity(r);
        refs.set_attribute("data-saved-key", &saved_key).unwrap();
        if open_keys.contains(&saved_key) {
            refs.set_attribute("open", "").unwrap();
        }
        let summary = doc().create_element("summary").unwrap();
        summary.set_text_content(Some("Saved publication references"));
        refs.append_child(&summary).unwrap();
        let body = doc().create_element("pre").unwrap();
        body.set_text_content(Some(&format!(
            "Content: {}\nMetadata: {}\n{}: {}",
            r["intent"]["contentHash"].as_str().unwrap_or(""),
            r["intent"]["metaHash"].as_str().unwrap_or(""),
            if historical.is_some() {
                "Saved case transaction"
            } else if receipt::case_id(r).is_some() {
                "Verified case transaction"
            } else {
                "Transaction to check"
            },
            receipt::submission_hash(r).unwrap_or("No hash returned")
        )));
        if r["action"] == "remove" {
            let target = doc().create_element("p").unwrap();
            target.set_text_content(Some(&format!(
                "Removal target: {} / Case {}",
                r["intent"]["targetModeration"].as_str().unwrap_or(""),
                r["intent"]["targetCaseId"].as_str().unwrap_or("")
            )));
            card.append_child(&target).unwrap();
        }
        refs.append_child(&body).unwrap();
        if let Some(label) = state
            .action()
            .filter(|_| receipt::submission_hash(r).is_some())
        {
            let button = doc().create_element("button").unwrap();
            button.set_attribute("type", "button").unwrap();
            bind_target(&button, r);
            button.set_text_content(Some(if check == Some(receipt::Status::Checking) {
                "Checking payment…"
            } else if historical.is_some() {
                "Recheck receipt and view case"
            } else {
                &label
            }));
            if a.borrow().busy || check == Some(receipt::Status::Checking) {
                button.set_attribute("disabled", "").unwrap();
            }
            card.append_child(&button).unwrap();
        }
        card.append_child(&refs).unwrap();
        if !history::resolved(r) {
            let recovery = doc().create_element("button").unwrap();
            recovery.set_class_name("secondary");
            recovery.set_attribute("type", "button").unwrap();
            recovery
                .set_attribute("data-request", &recovery::identity(r))
                .unwrap();
            recovery.set_text_content(Some("Recover this saved submission"));
            if a.borrow().busy {
                recovery.set_attribute("disabled", "").unwrap();
            }
            card.append_child(&recovery).unwrap();
        }
        el("publication-list").append_child(&card).unwrap();
    }
    text(
        "publication-list-note",
        if count == 0 {
            "No saved submissions for this account and deployment."
        } else {
            ""
        },
    );
    text(
        "publication-page",
        &format!("Page {} of {pages}", current + 1),
    );
    Ok(())
}
pub(super) fn historical(a: &Rc<RefCell<App>>) {
    let mut state = a.borrow_mut();
    state.refund_ready = false;
    if let Some(publication) = state.journey.publication.as_mut() {
        publication.verified = false;
    }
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
    let intent = if let Some(key) = key.as_ref() {
        let (p, who, _) = context(a)?;
        let records = journal(a).load_current(&p, &who)?;
        let record = records
            .iter()
            .find(|r| recovery::identity(r) == *key && history::submission(r))
            .ok_or("SAVED_REQUEST_NOT_FOUND")?;
        let hash = receipt::submission_hash(record)
            .ok_or("REQUEST_HASH_REQUIRED")?
            .to_owned();
        let intent = record["intent"].clone();
        let key = key.clone();
        let receipt = history::with_lock(a, move |state| {
            let hash = hash.clone();
            let key = key.clone();
            async move {
                if !owner.current(&state) {
                    return Err("CONTEXT_CHANGED");
                }
                recovery::check_for(&state, hash, Some(key), false, Some(&id.to_decimal())).await
            }
        })
        .await?;
        if receipt.pending {
            return Err("SUBMISSION_NOT_VERIFIED");
        }
        if receipt.submission != Some(id) {
            return Err("PUBLICATION_RECEIPT_CHANGED");
        }
        Some(intent)
    } else {
        None
    };
    read_case_inner(a, id, intent.as_ref(), Some(owner), key).await
}

pub(super) async fn open(a: &Rc<RefCell<App>>) -> Result<()> {
    let (p, who, epoch) = context(a)?;
    let target = a
        .borrow()
        .publication_target
        .clone()
        .ok_or("SAVED_REQUEST_NOT_FOUND")?;
    let key = target.key;
    let records = journal(a).load_current(&p, &who)?;
    let record = records
        .iter()
        .find(|r| recovery::identity(r) == key && history::submission(r))
        .ok_or("SAVED_REQUEST_NOT_FOUND")?
        .clone();
    let hash = receipt::submission_hash(&record).ok_or("INVALID_RECEIPT_HASH")?;
    let outcome = recovery::check_for(
        a,
        hash.to_owned(),
        Some(key),
        false,
        target.case_id.as_deref(),
    )
    .await?;
    active(a, epoch)?;
    let id = outcome.submission.ok_or(if outcome.pending {
        "SUBMISSION_NOT_VERIFIED"
    } else {
        "SUBMISSION_NOT_CREATED"
    })?;
    text(
        "read-label",
        &format!("Case {id} · Receipt verified. Checking moderation and current listings…"),
    );
    read_case(a, id, Some(&record["intent"])).await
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

pub(super) fn stage(
    c: &CaseInfo,
    schedule: &PairSchedule,
    now: u64,
) -> (&'static str, Option<u64>) {
    match c.phase {
        1 if now < schedule.deadline_a => ("In moderation · voting", Some(schedule.deadline_a)),
        1 | 2
            if now < schedule.deadline_b
                && !(c.phase == 1 && c.challenges == 0 && c.commits_a == 0) =>
        {
            ("In moderation · voting", Some(schedule.deadline_b))
        }
        1 | 2 => ("Commit windows closed — awaiting case progress", None),
        3 if c.outcome_seed_block != 0 => ("Awaiting outcome draw", None),
        3 if now >= c.phase_deadline => ("Reveal deadline reached — awaiting case progress", None),
        3 => (
            "In moderation · votes being revealed",
            Some(c.phase_deadline),
        ),
        4 => (
            "Preliminary outcome — challenge phase",
            Some(c.phase_deadline),
        ),
        5 => ("Finalized moderation outcome", None),
        6 => ("Unresolved — no final moderation outcome", None),
        _ => ("Unsupported case phase", None),
    }
}
fn time(seconds: u64) -> String {
    String::from(js_sys::Date::new(&((seconds as f64) * 1000.0).into()).to_iso_string())
}
fn next_step(
    case: &CaseInfo,
    height: u64,
    recovery: Option<&OutcomeRecovery>,
    refund: Option<&str>,
) -> String {
    if let Some(amount) = refund {
        let recipient = if case.action_type == 1 {
            "removal requester"
        } else {
            "listing submitter"
        };
        return format!("Refund owed at this read: {amount}. Anyone can trigger payment to the {recipient} ({}). A later request needs a fresh check.", case.submitter);
    }
    match case.phase {
        5 => return "The moderation outcome is final. Later approvals or removals can change current listings.".into(),
        6 => return "No submission refund remains owed at this read. There is no final moderation outcome.".into(),
        3 if case.outcome_seed_block != 0 => {}
        _ => return "Moderation is ongoing. Refresh this saved publication instead of submitting it again.".into(),
    }
    // An unavailable capability or history read never proves expiry.
    let Some(r) = recovery else {
        return "Could not verify draw recovery or expiry. Refresh the evidence. No new submission fee is needed.".into();
    };
    let action = if height <= case.outcome_seed_block {
        format!(
            "Wait for a block after the draw target ({}).",
            case.outcome_seed_block
        )
    } else if r.cached() {
        "The original hash is saved without a time limit. Anyone can submit the draw transaction."
            .into()
    } else if height < r.recover_until {
        format!("Anyone can try to draw or save the original hash through block {} inclusive. A failed history read does not allow early expiry.", r.recover_until)
    } else if height == r.recover_until {
        "This is the last recovery block. A new draw would arrive too late. Refresh to check for a saved hash.".into()
    } else if case.challenges == 0 {
        "Recovery ended without a saved hash. An explicit expiry transaction can make the case unresolved and its fee refundable. No refund is established yet.".into()
    } else {
        format!("Recovery ended without a saved hash. An explicit expiry transaction can finalize the last completed outcome ({}). It is not final yet.", crate::browser::presentation::choice(case.action_type, case.preliminary))
    };
    format!("{action} No new submission fee is needed.")
}
pub(super) async fn read_case(
    a: &Rc<RefCell<App>>,
    id: Uint256,
    expected: Option<&Value>,
) -> Result<()> {
    let key = if expected.is_some() {
        a.borrow()
            .publication_target
            .as_ref()
            .map(|t| t.key.clone())
    } else {
        None
    };
    read_case_inner(a, id, expected, None, key).await
}
async fn read_case_inner(
    a: &Rc<RefCell<App>>,
    id: Uint256,
    expected: Option<&Value>,
    owner: Option<journey::ReadOwner>,
    key: Option<String>,
) -> Result<()> {
    if owner.is_some_and(|owner| !owner.current(a)) {
        return Err("CONTEXT_CHANGED");
    }
    historical(a);
    if a.borrow()
        .journey
        .publication
        .as_ref()
        .is_none_or(|p| p.id != id.to_decimal())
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
    if expected.is_some_and(|intent| !matches(&case, &topics, intent, &who)) {
        return Err("SUBMISSION_MISMATCH");
    }
    if let Some(intent) = expected {
        removal::verify_target(target.as_deref(), intent)?;
    }
    let schedule = match schedule {
        Some(schedule) => schedule,
        None => io::schedule(&p, &ctx, id).await?,
    };
    let target_contract = if case.action_type == 1 {
        Some(target.unwrap_or_else(|| p.deployment.moderation.address.clone()))
    } else {
        None
    };
    let approval = target_contract
        .as_deref()
        .map(|addr| (addr, case.target_case_id));
    let (listed, owned) = io::membership(&p, &ctx, &case, &topics, approval).await?;
    let recovery = if case.outcome_seed_block != 0 && [3, 5, 6].contains(&case.phase) {
        io::view(
            &p,
            &ctx,
            &p.deployment.moderation.address,
            "outcomeRecoveryOf(uint256)",
            &id.abi(),
        )
        .await
        .ok()
        .and_then(|raw| decode_outcome_recovery(&raw, &case).ok())
    } else {
        None
    };
    active(a, epoch)?;
    io::finish(&p, &ctx).await?;
    wallet::check(p.deployment.chain_id, &who).await?;
    active(a, epoch)?;
    let now = crate::browser::transport::quantity(as_str(&ctx.source["timestamp"])?)?;
    let (phase, deadline) = stage(&case, &schedule, now);
    let when = deadline
        .map(|d| {
            format!(
                "\nPhase deadline: {} ({} remaining at this read)",
                time(d),
                crate::browser::presentation::duration(d.saturating_sub(now))
            )
        })
        .unwrap_or_default();
    let decision = if case.preliminary == 0 {
        "No outcome drawn"
    } else {
        crate::browser::presentation::choice(case.action_type, case.preliminary)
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
    let height = crate::browser::transport::quantity(as_str(&ctx.source["number"])?)?;
    let has_refund = owed != Uint256::ZERO;
    let refund = crate::browser::token_amounts::describe(owed, p.display.as_ref());
    let due = has_refund.then_some(refund.as_str());
    let next = next_step(&case, height, recovery.as_ref(), due);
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
    let body=format!("Case {id}\n{}\n{phase}{when}{history}{completed}\n{} outcome: {decision}\nCurrent index membership: {listed} of {} submitted topics listed.{target_note}\n{balance}{next}\nSource: block {height}, {}. Refresh for current evidence.\nContent: {}\nMetadata: {}",
        crate::browser::presentation::question(&case),match case.phase {5=>"Final",4=>"Preliminary",_=>"No final"},case.topic_count,time(now),case.content_hash,case.meta_hash);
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
        .and_then(|d| serde_json::from_slice::<Value>(&d.bytes).ok())
        .and_then(|m| m["title"].as_str().map(str::to_owned));
    a.borrow_mut().journey.publication = Some(journey::Publication {
        key,
        id: id.to_decimal(),
        title,
        phase: if matches!(case.phase, 4 | 5) {
            format!("{phase}: {decision}")
        } else {
            phase.to_owned()
        },
        membership: format!(
            "Listed topics: {listed} of {} submitted topics.{target_note}",
            case.topic_count
        ),
        next,
        source: format!(
            "Checked at block {height} · {}. Refresh for current status.",
            time(now)
        ),
        refund: has_refund,
        verified: true,
    });
    if owner.is_none() {
        input("caseid").set_value(&id.to_decimal());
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
