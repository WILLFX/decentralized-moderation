//! Durable submission references, with fresh receipt and case checks on every open.
use super::*;
use swarm_core::moderator::{
    decode_outcome_recovery, decode_schedule, CaseInfo, OutcomeRecovery, PairSchedule,
};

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
pub(super) fn matches(case: &CaseInfo, topics: &[String], intent: &Value, who: &str) -> bool {
    let Some(expected) = intent["topics"].as_array() else {
        return false;
    };
    let Some(content) = intent["contentHash"]
        .as_str()
        .and_then(|v| v.strip_prefix("0x"))
        .and_then(|v| hex::decode(v).ok())
    else {
        return false;
    };
    let Some(metadata) = intent["metaHash"]
        .as_str()
        .and_then(|v| v.strip_prefix("0x"))
        .and_then(|v| hex::decode(v).ok())
    else {
        return false;
    };
    let claim = swarm_core::keccak256_hex(&[content, metadata].concat());
    (if removal::is_intent(intent) {
        case.action_type == 1
            && intent["targetCaseId"]
                .as_str()
                .and_then(|v| Uint256::decimal(v).ok())
                == Some(case.target_case_id)
    } else {
        case.action_type == 0 && case.target_case_id == Uint256::ZERO
    }) && case.submitter.eq_ignore_ascii_case(who)
        && case.claim_key == claim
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
/// A pinned capability read may be unavailable on older deployments. Never infer
/// irrecoverable expiry from age alone or an RPC failure.
fn draw_status(case: &CaseInfo, height: u64, recovery: Option<&OutcomeRecovery>) -> String {
    if let Some(r) = recovery {
        if r.expired {
            return if case.challenges == 0 {
                "\nInitial draw expired; case unresolved. Current refund availability is shown below.".into()
            } else {
                "\nThe last completed outcome finalized after draw expiry. Ordinary settlement follows that fallback; it does not prove responsibility for the failed draw.".into()
            };
        }
    }
    if case.phase != 3 || case.outcome_seed_block == 0 {
        return String::new();
    }
    let Some(r) = recovery else {
        return "\nOriginal-hash recovery support could not be verified at this read. No expiry conclusion was accepted; refresh current evidence.".into();
    };
    if r.cached() {
        "\nOriginal draw hash saved. It remains drawable without an age limit; a draw still needs an explicit transaction.".into()
    } else if height <= case.outcome_seed_block {
        format!(
            "\nOutcome draw waits for a block after original target {}.",
            case.outcome_seed_block
        )
    } else if height <= r.recover_until {
        format!("\nOriginal-hash recovery remains within its window through block {}, inclusive. A failed history read does not permit early expiry.", r.recover_until)
    } else if case.challenges == 0 {
        "\nOriginal-hash recovery ended without a saved hash. An explicit expiry call can make the case unresolved and its fee refundable; no refund is yet inferred.".into()
    } else {
        format!("\nOriginal-hash recovery ended without a saved hash. An explicit expiry call can finalize the last completed outcome: {}. The case has not finalized merely because the boundary passed.", crate::browser::presentation::choice(case.action_type, case.preliminary))
    }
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
        None => decode_schedule(
            &io::view(
                &p,
                &ctx,
                &p.deployment.moderation.address,
                "pairScheduleOf(uint256)",
                &id.abi(),
            )
            .await?,
        )
        .map_err(|e| e.0)?,
    };
    let target_contract = if case.action_type == 1 {
        Some(target.unwrap_or_else(|| p.deployment.moderation.address.clone()))
    } else {
        None
    };
    let mut target_owned = 0;
    let mut listed = 0;
    for topic in topics.iter().take(case.topic_count as usize) {
        let raw = io::view(
            &p,
            &ctx,
            &p.deployment.index.address,
            "isListed(bytes32,bytes32)",
            &format!("{}{}", &case.claim_key[2..], &topic[2..]),
        )
        .await?;
        let value = Uint256::hex(&raw).map_err(|e| e.0)?;
        if value == Uint256::from_u64(1) {
            listed += 1;
            if let Some(target) = target_contract
                .as_ref()
                .filter(|_| p.deployment.persistent.is_some())
            {
                let entry =
                    swarm_core::search::pair_hash(&case.claim_key, topic).map_err(|e| e.0)?;
                let raw = io::view(
                    &p,
                    &ctx,
                    &p.deployment.index.address,
                    "originOf(bytes32)",
                    &entry[2..],
                )
                .await?;
                let origin =
                    swarm_core::versioning::decode_origin(&p.deployment, &raw).map_err(|e| e.0)?;
                if origin.moderation.eq_ignore_ascii_case(target)
                    && origin.case_id == case.target_case_id
                {
                    target_owned += 1;
                }
            }
        } else if value != Uint256::ZERO {
            return Err("INVALID_MEMBERSHIP");
        }
    }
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
    let next = if owed != Uint256::ZERO {
        if case.action_type == 1 {
            "The refund goes to the account that requested removal. Anyone can trigger the transfer."
        } else {
            "The refund goes to the account that submitted this listing. Anyone can trigger the transfer."
        }
    } else if case.phase == 6 {
        "No submission refund remains owed at this read. There is no final moderation outcome."
    } else if case.phase == 5 {
        "The moderation outcome is final. Current membership is reported separately because later removal or listing decisions can change it."
    } else {
        "The submission is still under moderation. Do not submit it again to refresh its status; return to this saved publication and read its current state."
    };
    let draw = draw_status(
        &case,
        crate::browser::transport::quantity(as_str(&ctx.source["number"])?)?,
        recovery.as_ref(),
    );
    let completed = if [5, 6].contains(&case.phase) && case.finalized_at != 0 {
        format!("\nModeration completed: {}.", time(case.finalized_at))
    } else {
        String::new()
    };
    let height = crate::browser::transport::quantity(as_str(&ctx.source["number"])?)?;
    let refund = crate::browser::token_amounts::describe(owed, p.display.as_ref());
    let target_note = target_contract.as_ref().map(|target| {
        let ownership = if p.deployment.persistent.is_some() {
            format!(" Still listed under target: {target_owned}; under another approval: {}.", listed - target_owned)
        } else { String::new() };
        format!("\nRemoval target: {target} / Case {}.{ownership} Current membership is not a count of rows deleted by this removal.",case.target_case_id)
    }).unwrap_or_default();
    let body=format!("Case {id}\n{}\n{phase}{when}{draw}{completed}\n{} outcome: {decision}\nCurrent index membership: {listed} of {} submitted topics listed.{target_note}\nRefund owed: {refund}; recipient {}.\n{next}\nSource: block {height}, {}. Refresh for current evidence.\nContent: {}\nMetadata: {}",
        crate::browser::presentation::question(&case),match case.phase {5=>"Final",4=>"Preliminary",_=>"No final"},case.topic_count,case.submitter,time(now),case.content_hash,case.meta_hash);
    if owner.is_some_and(|owner| !owner.current(a)) {
        return Err("CONTEXT_CHANGED");
    }
    let publication_key = key;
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
        key: publication_key,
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
        next: if owed != Uint256::ZERO {
            format!("Refund owed at this read: {refund}. Recipient: {}. A later request needs a fresh check.",case.submitter)
        } else if !draw.is_empty() {
            "Review completion needs a permissionless operator transaction. This page watches for the result; no additional publication payment is needed.".into()
        } else {
            next.to_owned()
        },
        source: format!(
            "Checked at block {height} · {}. Refresh for current status.",
            time(now)
        ),
        refund: owed != Uint256::ZERO,
        verified: true,
    });
    if owner.is_none() {
        input("caseid").set_value(&id.to_decimal());
    }
    a.borrow_mut().refund_ready = owed != Uint256::ZERO;
    text("case", &body);
    if expected.is_some() {
        text(
            "publication-feedback",
            "Current case, membership and refund checked. No transaction was requested.",
        );
    }
    Ok(())
}
