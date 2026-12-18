//! Durable submission references, with fresh receipt and case checks on every open.
use super::*;
use swarm_core::moderator::{
    decode_outcome_recovery, decode_schedule, CaseInfo, OutcomeRecovery, PairSchedule,
};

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
        let Some(key) = event
            .target()
            .and_then(|e| e.dyn_into::<Element>().ok())
            .and_then(|e| e.get_attribute("data-publication"))
        else {
            return;
        };
        state.borrow_mut().publication_target = Some(key);
        dispatch(state.clone(), Action::OpenPublication);
    });
    el("publication-list")
        .add_event_listener_with_callback("click", handler.as_ref().unchecked_ref())?;
    el("view-submitted-publication")
        .add_event_listener_with_callback("click", handler.as_ref().unchecked_ref())?;
    handler.forget();
    Ok(())
}
pub(super) fn render(a: &Rc<RefCell<App>>) -> Result<()> {
    let (p, who, _) = context(a)?;
    let records = journal(a).load_current(&p, &who)?;
    el("publication-list").set_text_content(None);
    let mut count = 0;
    let submissions = records
        .iter()
        .rev()
        .filter(|r| history::submission(r))
        .collect::<Vec<_>>();
    let pages = submissions.len().div_ceil(ledger::PAGE).max(1);
    let current = a.borrow().publication_page.min(pages - 1);
    a.borrow_mut().publication_page = current;
    text("publication-page",&format!("Publication page {} of {pages}; {} saved submission records, including archived history.",current+1,submissions.len()));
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
        let id = r["caseEvidence"]["caseId"].as_str();
        heading.set_text_content(Some(
            &id.map(|id| {
                format!(
                    "{}Case {id}",
                    if r["action"] == "remove" {
                        "Removal request: "
                    } else {
                        ""
                    }
                )
            })
            .unwrap_or_else(|| {
                if r["action"] == "remove" {
                    "Removal awaiting receipt verification".into()
                } else {
                    "Submission awaiting receipt verification".into()
                }
            }),
        ));
        card.append_child(&heading).unwrap();
        let status = doc().create_element("p").unwrap();
        status.set_text_content(Some(&if let Some(id)=id {
            format!("Submitted for moderation · Case {id}. View the case for its current outcome.")
        } else if !r["caseHint"].is_null() {
            format!("Imported case hint: {}. This is not verified case identity. Check the actual submission receipt before opening a case.",r["caseHint"].as_str().unwrap_or(""))
        } else {format!("Saved submission state: {}. A broadcast or approval alone does not verify a submitted case.",r["state"].as_str().unwrap_or(""))}));
        card.append_child(&status).unwrap();
        let refs = doc().create_element("details").unwrap();
        let summary = doc().create_element("summary").unwrap();
        summary.set_text_content(Some("Saved publication references"));
        refs.append_child(&summary).unwrap();
        let body = doc().create_element("pre").unwrap();
        body.set_text_content(Some(&format!(
            "Content: {}\nMetadata: {}\nSubmission transaction: {}",
            r["intent"]["contentHash"].as_str().unwrap_or(""),
            r["intent"]["metaHash"].as_str().unwrap_or(""),
            r["caseEvidence"]["transactionHash"]
                .as_str()
                .or(r["candidateHash"].as_str())
                .or(r["hash"].as_str())
                .unwrap_or("No hash returned")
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
        card.append_child(&refs).unwrap();
        if !["failed", "cancelled", "rejected"].contains(&r["state"].as_str().unwrap_or(""))
            && (!r["hash"].is_null() || !r["candidateHash"].is_null())
        {
            let button = doc().create_element("button").unwrap();
            button.set_attribute("type", "button").unwrap();
            button
                .set_attribute("data-publication", &recovery::identity(r))
                .unwrap();
            button.set_text_content(Some(
                &id.map(|id| format!("View case {id}"))
                    .unwrap_or_else(|| "Check payment and view case".into()),
            ));
            if a.borrow().busy {
                button.set_attribute("disabled", "").unwrap();
            }
            card.append_child(&button).unwrap();
        }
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
            "No saved submissions for this account and deployment. Import public history if a submission is missing."
        } else {
            "These are saved submission records for this account and deployment. Use a card to refresh its status; you do not need to copy a case ID or scan the global queue."
        },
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
        let hash = history::recovery_hash(record)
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
                recovery::check_for(&state, hash, Some(key), false).await
            }
        })
        .await?;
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
    historical(a);
    if a.borrow()
        .journey
        .publication
        .as_ref()
        .and_then(|p| p.key.as_ref())
        != a.borrow().publication_target.as_ref()
    {
        journey::clear_publication(a);
    }

    text("case","Current case evidence has not been read for this saved request. Its submission receipt must be verified first.");
    a.borrow_mut().refund_ready = false;
    let (p, who, epoch) = context(a)?;
    let key = a
        .borrow()
        .publication_target
        .clone()
        .ok_or("SAVED_REQUEST_NOT_FOUND")?;
    let records = journal(a).load_current(&p, &who)?;
    let record = records
        .iter()
        .find(|r| recovery::identity(r) == key && history::submission(r))
        .ok_or("SAVED_REQUEST_NOT_FOUND")?
        .clone();
    let hash = record["caseEvidence"]["transactionHash"]
        .as_str()
        .or(record["candidateHash"].as_str())
        .or(record["resolution"]["hash"].as_str())
        .or(record["hash"].as_str())
        .ok_or("INVALID_RECEIPT_HASH")?;
    input("txhash").set_value(hash);
    a.borrow_mut().recovery_target = Some(key);
    let id = recovery::check(a)
        .await?
        .submission
        .ok_or("SUBMISSION_NOT_VERIFIED")?;
    active(a, epoch)?;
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
        a.borrow().publication_target.clone()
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
    let (case, owed, topics) = io::case(&p, &ctx, id).await?;
    if expected.is_some_and(|intent| !matches(&case, &topics, intent, &who)) {
        return Err("SUBMISSION_MISMATCH");
    }
    if let Some(intent) = expected {
        removal::verify_target(&p, &ctx, id, &case, intent).await?;
    }
    let schedule = decode_schedule(
        &io::view(
            &p,
            &ctx,
            &p.deployment.moderation.address,
            "pairScheduleOf(uint256)",
            &id.abi(),
        )
        .await?,
    )
    .map_err(|e| e.0)?;
    let target_contract = if case.action_type == 1 {
        Some(
            crate::browser::versioning::case(&p, &ctx.pin, id, &case)
                .await?
                .unwrap_or_else(|| p.deployment.moderation.address.clone()),
        )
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
        "A submission refund is available. The refund control pays the original submitter; it does not pay another connected account."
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
        crate::browser::presentation::question(&case),if case.phase==5 {"Final"} else {"Preliminary"},case.topic_count,case.submitter,time(now),case.content_hash,case.meta_hash);
    if owner.is_some_and(|owner| !owner.current(a)) {
        return Err("CONTEXT_CHANGED");
    }
    let publication_key = key;
    let title = a
        .borrow()
        .draft
        .as_ref()
        .filter(|d| d.meta_hash == case.meta_hash && d.content_hash == case.content_hash)
        .and_then(|d| serde_json::from_slice::<Value>(&d.bytes).ok())
        .and_then(|m| m["title"].as_str().map(str::to_owned));
    a.borrow_mut().journey.publication = Some(journey::Publication {
        key: publication_key,
        id: id.to_decimal(),
        title,
        phase: if case.phase < 4 {
            phase.to_owned()
        } else {
            format!("{phase}: {decision}")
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
