//! Removal review uses an existing approval; payments use the shared request journal.
use super::*;
use progress::enabled;
use swarm_core::moderator::{decode_bool, CaseInfo};

#[derive(Clone)]
pub(super) struct Target {
    pub contract: String,
    pub id: Uint256,
    pub case: CaseInfo,
    pub topics: Vec<String>,
    owned: Vec<String>,
    support: Option<String>,
    acknowledged_fee: Option<Uint256>,
}
impl Target {
    pub fn intent(&self, amount: Uint256) -> Value {
        json!({"targetModeration":self.contract,"targetCaseId":self.id.to_decimal(),
            "contentHash":self.case.content_hash,"metaHash":self.case.meta_hash,
            "topics":self.topics,"fee":amount.to_decimal()})
    }
}
pub(super) fn is_intent(i: &Value) -> bool {
    i.get("targetModeration").is_some()
}
pub(super) fn reference(p: &ModeratorProfile) -> Result<(String, Uint256, Option<String>)> {
    let input = value("removal-case");
    let mut fields = input.trim().splitn(4, ':');
    let err = "REMOVAL_CASE_REQUIRED";
    if fields.next() != Some(p.deployment.chain_id.to_string().as_str()) {
        return Err(err);
    }
    let address = fields.next().ok_or(err)?;
    swarm_core::versioning::version(&p.deployment, address).map_err(|e| e.0)?;
    let id = positive(fields.next().ok_or(err)?).map_err(|_| err)?;
    let topic = fields
        .next()
        .map(Uint256::hex)
        .transpose()
        .map_err(|_| err)?;
    if topic == Some(Uint256::ZERO) {
        return Err(err);
    }
    Ok((
        address.to_ascii_lowercase(),
        id,
        topic.map(|n| format!("0x{}", n.abi())),
    ))
}
async fn target(p: &ModeratorProfile, ctx: &io::Context) -> Result<Target> {
    let (address, id, support) = reference(p)?;
    let family = p
        .deployment
        .persistent
        .as_ref()
        .ok_or("REMOVAL_FAMILY_REQUIRED")?;
    let origin = swarm_core::versioning::select(p, &address).map_err(|e| e.0)?;
    crate::browser::versioning::verify_deployment(
        &origin.deployment,
        &ctx.pin,
        |method, args| rpc(p, method, args),
        None,
        |error, _| error,
    )
    .await?;
    let io::CaseRead { case, topics, .. } = io::case(&origin, ctx, id).await?;
    let binding = swarm_core::search::candidate(id, &case, topics)
        .map_err(|e| e.0)?
        .ok_or("REMOVAL_APPROVED_LIST_REQUIRED")?;
    if support
        .as_ref()
        .is_some_and(|k| !binding.topics.contains(k))
    {
        return Err("REMOVAL_CASE_REQUIRED");
    }
    let authority = &family.authority.address;
    let args = swarm_core::versioning::registration_args(&address, id).map_err(|e| e.0)?;
    let key = io::view(p, ctx, authority, "targetKey(address,uint256)", &args).await?;
    Uint256::hex(&key).map_err(|e| e.0)?;
    let removed = io::view(p, ctx, authority, "removed(bytes32)", &key[2..]).await?;
    if decode_bool(&removed).map_err(|e| e.0)? {
        return Err("REMOVAL_ALREADY_COMPLETED");
    }
    let open = io::view(p, ctx, authority, "openRemoval(bytes32)", &key[2..]).await?;
    if open.len() != 130
        || !open.starts_with("0x")
        || !open[2..].bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Err("INVALID_ABI_RESULT");
    }
    if open[2..].bytes().any(|b| b != b'0') {
        return Err("REMOVAL_ALREADY_OPEN");
    }
    let (_, owned) = io::membership(p, ctx, &case, &binding.topics, Some((&address, id))).await?;
    Ok(Target {
        contract: address,
        support,
        acknowledged_fee: None,
        id,
        case,
        topics: binding.topics,
        owned,
    })
}
pub(super) async fn review(a: &Rc<RefCell<App>>) -> Result<String> {
    a.borrow_mut().removal = None;
    input("removal-ack").set_checked(false);
    let (p, _, epoch) = context(a)?;
    let ctx = io::begin(&p).await?;
    crate::browser::versioning::require_active(&p, &ctx.pin).await?;
    let t = target(&p, &ctx).await?;
    active(a, epoch)?;
    progress::refresh_funds_at(a, true, Some(ctx)).await?;
    active(a, epoch)?;
    if value("removal-fee").trim().is_empty() {
        minimum(a)?;
    }
    a.borrow_mut().removal = Some(t);
    Ok("Target approval and fee checked. Review them before requesting removal.".into())
}
pub(super) async fn fresh(
    a: &Rc<RefCell<App>>,
    p: &ModeratorProfile,
    ctx: &io::Context,
) -> Result<Value> {
    let (_, who, epoch) = context(a)?;
    let old = a
        .borrow()
        .removal
        .clone()
        .ok_or("REMOVAL_REVIEW_REQUIRED")?;
    let amount = progress::amount(a, "removal-fee")?;
    if !input("removal-ack").checked() || old.acknowledged_fee != Some(amount) {
        return Err("REMOVAL_REVIEW_REQUIRED");
    }
    let current = target(p, ctx).await;
    active(a, epoch)?;
    let current = current.inspect_err(|_| input("removal-ack").set_checked(false))?;
    let intent = current.intent(amount);
    if old.intent(amount) != intent || old.support != current.support {
        input("removal-ack").set_checked(false);
        a.borrow_mut().removal = None;
        return Err("REMOVAL_TARGET_CHANGED");
    }
    if old.owned != current.owned {
        input("removal-ack").set_checked(false);
        io::finish(p, ctx).await?;
        wallet::check(p.deployment.chain_id, &who).await?;
        active(a, epoch)?;
        a.borrow_mut().removal = Some(current);
        let _ = el("removal-topics").set_attribute("open", "");
        return Err("REMOVAL_SCOPE_CHANGED");
    }
    Ok(intent)
}
pub(super) fn minimum(a: &Rc<RefCell<App>>) -> Result<()> {
    progress::minimum(a, "removal-fee")?;
    input("removal-ack").set_checked(false);
    Ok(())
}
pub(super) fn verify_target(target: Option<&str>, intent: &Value) -> Result<()> {
    if !is_intent(intent) {
        return Ok(());
    }
    if !target.is_some_and(|t| {
        intent["targetModeration"]
            .as_str()
            .is_some_and(|expected| t.eq_ignore_ascii_case(expected))
    }) {
        return Err("SUBMISSION_MISMATCH");
    }
    Ok(())
}
pub(super) fn render(
    a: &Rc<RefCell<App>>,
    check: progress::PaymentCheck<'_>,
    records: Option<&[Value]>,
) {
    let s = a.borrow();
    text(
        "removal-context",
        &s.profile
            .as_ref()
            .map(|p| {
                format!(
                    "Submitting to {} on {}",
                    p.deployment.moderation.address,
                    progress::network(p.deployment.chain_id)
                )
            })
            .unwrap_or_else(|| "Connect your wallet first.".into()),
    );
    text("removal-funds", &journey::review_cost(&s));
    let _ = el("removal-submit-card").set_attribute(
        "data-ready",
        if s.removal.is_some() { "true" } else { "false" },
    );
    let mut warning = "";
    if let Some(t) = &s.removal {
        let summary = format!(
            "Approval #{} currently controls {} of {} topics.",
            t.id,
            t.owned.len(),
            t.topics.len()
        );
        text("removal-target-summary", &summary);
        let mut details = format!(
            "{} / Case {}\nContent: {}\nMetadata: {}",
            t.contract, t.id, t.case.content_hash, t.case.meta_hash
        );
        for key in &t.topics {
            let effect = if t.owned.contains(key) {
                "Affected"
            } else {
                "Unlisted or superseded"
            };
            let selected = if t.support.as_ref() == Some(key) {
                " (Search match)"
            } else {
                ""
            };
            details.push_str(&format!("\n{effect}{selected}: {key}"));
        }
        text("removal-target", &details);
        if t.owned.is_empty() {
            warning = "No listings currently belong to this approval. You may pay the fee without removing any listing.";
        } else if t.support.as_ref().is_some_and(|k| !t.owned.contains(k)) {
            warning = "The topic from Search no longer belongs to this approval. Check the remaining affected topics.";
        }
    } else {
        text(
            "removal-target-summary",
            "Read an approval before preparing payment.",
        );
        text("removal-target", "");
    }
    journey::hidden("removal-owned-warning", warning.is_empty());
    text("removal-owned-warning", warning);
    let amount = progress::amount(a, "removal-fee").ok();
    text(
        "removal-exact",
        &amount
            .map(|n| {
                format!(
                    "Fee: {}. Wallet gas is separate.",
                    crate::browser::token_amounts::describe(
                        n,
                        s.profile.as_ref().and_then(|p| p.display.as_ref())
                    )
                )
            })
            .unwrap_or_else(|| "Enter a valid fee.".into()),
    );
    let profile = s
        .profile
        .as_ref()
        .filter(|p| p.deployment.persistent.is_some());
    let permitted = profile.is_some_and(|p| p.purpose.is_standard()) && s.account.is_some();
    let funded = s.funding.as_ref().zip(amount);
    let allowed = funded.is_some_and(|(f, n)| f.allowance >= n);
    let error;
    let blocked = if s.busy {
        Some("Checking the request and wallet status…")
    } else if check.manual() && value("removal-case").trim().is_empty() {
        Some("Enter an approval reference, or open Saved requests to check a previous payment.")
    } else if check.manual() {
        Some("Use Saved requests to resolve the pending payment. Nothing will be resent.")
    } else if check.available() {
        Some("Checking this payment automatically. You can also check it now.")
    } else if profile.is_some_and(|p| !p.purpose.is_standard()) {
        Some("This source is for existing work only. Saved cases and refunds remain available.")
    } else if !permitted {
        Some("Choose a persistent source and connect your wallet before requesting removal.")
    } else if records.is_none() || s.journal.has_faults() {
        Some("Resolve the saved-request storage problem before payment.")
    } else if s.removal.is_none() {
        Some("Read the target approval first.")
    } else if amount.is_none() {
        Some("Enter a valid removal fee.")
    } else if let (Some(p), Some(who), Some(t), Some((f, n)), Some(rows)) =
        (profile, &s.account, &s.removal, funded, records)
    {
        if f.active_version
            .as_ref()
            .is_none_or(|v| !v.eq_ignore_ascii_case(&p.deployment.moderation.address))
        {
            Some("Choose the active contract in Account before paying.")
        } else if let Err(code) =
            history::guard_family_state(a, p, who, rows, "remove", &t.intent(n), "")
        {
            error = progress::explain(a, code, "Check saved requests in the original contract.");
            Some(error.as_str())
        } else if n < f.minimum {
            Some("The fee is below the current minimum.")
        } else if f.balance < n {
            Some("The token balance is below this fee. Fund the account before continuing.")
        } else if !input("removal-ack").checked() || t.acknowledged_fee != amount {
            Some("Acknowledge the exact target approval, affected topics and fee.")
        } else {
            None
        }
    } else {
        Some("Refresh the fee and balances.")
    };
    let next = if allowed {
        "Submit explicitly to pay the fee and open a removal case."
    } else {
        "Approve the exact fee, then check its receipt before submitting."
    };
    text("removal-next", blocked.unwrap_or(next));
    text(
        "removal-receipt",
        if check.manual() {
            "Open saved requests"
        } else {
            "Check payment"
        },
    );
    journey::hidden("removal-receipt", !check.available());
    journey::hidden("approve-removal", check.available() || allowed);
    journey::hidden("submit-removal", check.available() || !allowed);
    for (id, yes) in [
        ("read-removal", permitted),
        ("removal-funds-refresh", s.account.is_some()),
        ("removal-minimum", s.funding.is_some()),
        ("removal-ack", s.removal.is_some()),
        ("approve-removal", blocked.is_none() && !allowed),
        ("submit-removal", blocked.is_none() && allowed),
        ("removal-receipt", check.available()),
    ] {
        enabled(id, yes && !s.busy);
    }
}
pub(super) fn bind(a: &Rc<RefCell<App>>) -> std::result::Result<(), JsValue> {
    for id in ["removal-case", "removal-fee", "removal-ack"] {
        let state = a.clone();
        let cb = Closure::<dyn FnMut(web_sys::Event)>::new(move |_| {
            if state.borrow().busy {
                return;
            }
            if id != "removal-ack" {
                input("removal-ack").set_checked(false);
            }
            let fee = if input("removal-ack").checked() {
                progress::amount(&state, "removal-fee").ok()
            } else {
                None
            };
            let mut s = state.borrow_mut();
            s.epoch = s.epoch.wrapping_add(1);
            if id == "removal-case" {
                s.removal = None;
                text("removal-feedback", "");
                text("notice", "");
            } else if let Some(t) = &mut s.removal {
                t.acknowledged_fee = fee;
            }
            drop(s);
            progress::render(&state);
        });
        el(id).add_event_listener_with_callback(
            if id == "removal-ack" {
                "change"
            } else {
                "input"
            },
            cb.as_ref().unchecked_ref(),
        )?;
        cb.forget();
    }
    Ok(())
}
