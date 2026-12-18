//! Removal review uses an existing approval; payments use the shared request journal.
use super::*;
use swarm_core::moderator::{decode_bool, CaseInfo};

#[derive(Clone)]
pub(super) struct Target {
    pub contract: String,
    pub id: Uint256,
    pub case: CaseInfo,
    pub topics: Vec<String>,
    pub owned: usize,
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
pub(super) fn amount(a: &Rc<RefCell<App>>) -> Result<Uint256> {
    let s = a.borrow();
    let p = s.profile.as_ref().ok_or("PROFILE_REQUIRED")?;
    crate::browser::token_amounts::parse(&value("removal-fee"), p.display.as_ref())
}
pub(super) async fn target(
    p: &ModeratorProfile,
    ctx: &io::Context,
    address: &str,
    id: Uint256,
) -> Result<Target> {
    let family = p
        .deployment
        .persistent
        .as_ref()
        .ok_or("REMOVAL_FAMILY_REQUIRED")?;
    let origin = swarm_core::versioning::select(p, address).map_err(|e| e.0)?;
    crate::browser::versioning::verify_deployment(
        &origin.deployment,
        &ctx.pin,
        |method, args| rpc(p, method, args),
        None,
        |error, _| error,
    )
    .await?;
    let (case, _, topics) = io::case(&origin, ctx, id).await?;
    let binding = swarm_core::search::candidate(id, &case, topics)
        .map_err(|e| e.0)?
        .ok_or("REMOVAL_APPROVED_LIST_REQUIRED")?;
    let key = io::view(
        p,
        ctx,
        &family.authority.address,
        "targetKey(address,uint256)",
        &swarm_core::versioning::registration_args(address, id).map_err(|e| e.0)?,
    )
    .await?;
    Uint256::hex(&key).map_err(|e| e.0)?;
    if decode_bool(
        &io::view(
            p,
            ctx,
            &family.authority.address,
            "removed(bytes32)",
            &key[2..],
        )
        .await?,
    )
    .map_err(|e| e.0)?
    {
        return Err("REMOVAL_ALREADY_COMPLETED");
    }
    let open = io::view(
        p,
        ctx,
        &family.authority.address,
        "openRemoval(bytes32)",
        &key[2..],
    )
    .await?;
    if open.len() != 130
        || !open.starts_with("0x")
        || !open[2..].bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Err("INVALID_ABI_RESULT");
    }
    if open[2..].bytes().any(|b| b != b'0') {
        return Err("REMOVAL_ALREADY_OPEN");
    }
    let mut owned = 0;
    for topic in &binding.topics {
        let args = format!("{}{}", &case.claim_key[2..], &topic[2..]);
        if decode_bool(
            &io::view(
                p,
                ctx,
                &p.deployment.index.address,
                "isListed(bytes32,bytes32)",
                &args,
            )
            .await?,
        )
        .map_err(|e| e.0)?
        {
            let entry = swarm_core::search::pair_hash(&case.claim_key, topic).map_err(|e| e.0)?;
            let raw = io::view(
                p,
                ctx,
                &p.deployment.index.address,
                "originOf(bytes32)",
                &entry[2..],
            )
            .await?;
            let current =
                swarm_core::versioning::decode_origin(&p.deployment, &raw).map_err(|e| e.0)?;
            if current.moderation.eq_ignore_ascii_case(address) && current.case_id == id {
                owned += 1;
            }
        }
    }
    Ok(Target {
        contract: address.to_ascii_lowercase(),
        id,
        case,
        topics: binding.topics,
        owned,
    })
}
pub(super) async fn review(a: &Rc<RefCell<App>>) -> Result<String> {
    a.borrow_mut().removal = None;
    input("removal-ack").set_checked(false);
    let (p, who, epoch) = context(a)?;
    let ctx = io::begin(&p).await?;
    crate::browser::versioning::require_active(&p, &ctx.pin).await?;
    let t = target(
        &p,
        &ctx,
        &value("removal-contract"),
        positive(&value("removal-case")).map_err(|_| "REMOVAL_CASE_REQUIRED")?,
    )
    .await?;
    io::finish(&p, &ctx).await?;
    wallet::check(p.deployment.chain_id, &who).await?;
    active(a, epoch)?;
    progress::refresh_funds(a).await?;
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
    if !input("removal-ack").checked() {
        return Err("REMOVAL_REVIEW_REQUIRED");
    }
    let epoch = a.borrow().epoch;
    let old = a
        .borrow()
        .removal
        .clone()
        .ok_or("REMOVAL_REVIEW_REQUIRED")?;
    if old.contract != value("removal-contract")
        || old.id != positive(&value("removal-case")).map_err(|_| "REMOVAL_CASE_REQUIRED")?
    {
        return Err("REMOVAL_TARGET_CHANGED");
    }
    let current = target(p, ctx, &old.contract, old.id).await?;
    let amount = amount(a)?;
    if old.intent(amount) != current.intent(amount) {
        return Err("REMOVAL_TARGET_CHANGED");
    }
    active(a, epoch)?;
    a.borrow_mut().removal = Some(current.clone());
    render(a);
    Ok(current.intent(amount))
}
pub(super) fn minimum(a: &Rc<RefCell<App>>) -> Result<()> {
    let s = a.borrow();
    let p = s.profile.as_ref().ok_or("PROFILE_REQUIRED")?;
    let f = s.funding.as_ref().ok_or("FUNDING_READ_REQUIRED")?;
    input("removal-fee").set_value(&crate::browser::token_amounts::decimal(
        f.minimum,
        p.display.as_ref().map(|d| d.decimals).unwrap_or(0),
    ));
    input("removal-ack").set_checked(false);
    Ok(())
}
pub(super) async fn verify_target(
    p: &ModeratorProfile,
    ctx: &io::Context,
    id: Uint256,
    c: &CaseInfo,
    intent: &Value,
) -> Result<()> {
    if !is_intent(intent) {
        return Ok(());
    }
    let target = crate::browser::versioning::case(p, &ctx.pin, id, c).await?;
    if !target.as_deref().is_some_and(|t| {
        intent["targetModeration"]
            .as_str()
            .is_some_and(|expected| t.eq_ignore_ascii_case(expected))
    }) {
        return Err("SUBMISSION_MISMATCH");
    }
    Ok(())
}
fn enabled(id: &str, yes: bool) {
    if yes {
        let _ = el(id).remove_attribute("disabled");
    } else {
        let _ = el(id).set_attribute("disabled", "");
    }
}
pub(super) fn render(a: &Rc<RefCell<App>>) {
    let s = a.borrow();
    let options = s
        .profile
        .as_ref()
        .and_then(|p| p.deployment.persistent.as_ref())
        .map(|f| {
            f.versions
                .iter()
                .map(|v| v.moderation.address.clone())
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let select = el("removal-contract")
        .dyn_into::<web_sys::HtmlSelectElement>()
        .unwrap();
    let key = options.join(",");
    if select.get_attribute("data-options").as_deref() != Some(&key) {
        select.set_text_content(None);
        for address in options {
            let option = doc().create_element("option").unwrap();
            option
                .set_attribute("value", &address.to_ascii_lowercase())
                .unwrap();
            option.set_text_content(Some(&address));
            select.append_child(&option).unwrap();
        }
        let _ = select.set_attribute("data-options", &key);
        if let Some(p) = &s.profile {
            select.set_value(&p.deployment.moderation.address.to_ascii_lowercase());
        }
    }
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
    text(
        "removal-target-summary",
        &s.removal
            .as_ref()
            .map(|t| {
                format!(
                    "Approval Case {}: {} of {} topics currently belong to this approval.",
                    t.id,
                    t.owned,
                    t.topics.len()
                )
            })
            .unwrap_or_else(|| "Read an approval before preparing payment.".into()),
    );
    let zero_owned = s.removal.as_ref().is_some_and(|t| t.owned == 0);
    journey::hidden("removal-owned-warning", !zero_owned);
    text(
        "removal-owned-warning",
        if zero_owned {
            "0 topics are currently listed under this target approval. They are unlisted or belong to newer approvals. This request still costs a fee and may remove no current listing."
        } else {
            ""
        },
    );
    text("removal-target", &s.removal.as_ref().map(|t| format!("Target approval: {} / Case {}\nContent: {}\nMetadata: {}\nTopic keys: {}\nStill listed under this approval: {} of {} topics. Newer approvals are not removed by this request.",t.contract,t.id,t.case.content_hash,t.case.meta_hash,t.topics.join(", "),t.owned,t.topics.len())).unwrap_or_else(||"Read an approved listing to prepare a removal request.".into()));
    let amount = amount(a).ok();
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
    let records = context(a).and_then(|(p, who, _)| journal(a).load_current(&p, &who));
    let unsettled = records.as_ref().is_ok_and(|rows| {
        rows.iter().any(|r| {
            history::blocks_payment(r) && (r["action"] == "approve" || r["action"] == "remove")
        })
    });
    let permitted = s
        .profile
        .as_ref()
        .is_some_and(|p| p.purpose.is_standard() && p.deployment.persistent.is_some())
        && s.account.is_some();
    let ready = !s.busy
        && permitted
        && s.removal.is_some()
        && input("removal-ack").checked()
        && records.is_ok()
        && !s.journal.has_faults()
        && !unsettled
        && s.funding.as_ref().zip(amount).is_some_and(|(f, n)| {
            n >= f.minimum
                && f.balance >= n
                && f.active_version.as_ref().is_some_and(|v| {
                    s.profile
                        .as_ref()
                        .is_some_and(|p| v.eq_ignore_ascii_case(&p.deployment.moderation.address))
                })
        });
    let allowed = s
        .funding
        .as_ref()
        .zip(amount)
        .is_some_and(|(f, n)| f.allowance >= n);
    journey::hidden("approve-removal", allowed);
    journey::hidden("submit-removal", !allowed);
    let _ = el("approve-removal").set_attribute("data-primary", "true");
    let _ = el("submit-removal").set_attribute("data-primary", "true");
    for (id, yes) in [
        ("read-removal", permitted),
        ("removal-funds-refresh", s.account.is_some()),
        ("removal-minimum", s.funding.is_some()),
        ("removal-ack", s.removal.is_some()),
        ("approve-removal", ready && !allowed),
        ("submit-removal", ready && allowed),
        (
            "removal-approval-receipt",
            records
                .as_ref()
                .is_ok_and(|rs| rs.iter().any(|r| r["action"] == "approve")),
        ),
        (
            "removal-receipt",
            records
                .as_ref()
                .is_ok_and(|rs| rs.iter().any(|r| r["action"] == "remove")),
        ),
    ] {
        enabled(id, yes && !s.busy);
    }
    text(
        "removal-next",
        if s.busy {
            "Working. Check the saved request and wallet status."
        } else if s.profile.as_ref().is_some_and(|p| !p.purpose.is_standard()) {
            "This source is for existing work. New removal requests are disabled; saved cases and refunds remain available."
        } else if !permitted {
            "Choose a persistent source and connect your wallet before requesting removal."
        } else if unsettled {
            "Waiting for confirmation. Known transactions are checked automatically here; use Saved requests for a missing or replacement hash."
        } else if s.removal.is_none() {
            "Read the target approval first."
        } else if amount.is_none() {
            "Enter a valid removal fee."
        } else if s.funding.is_none() {
            "Refresh the fee and balances."
        } else if s
            .funding
            .as_ref()
            .zip(amount)
            .is_some_and(|(f, n)| n < f.minimum)
        {
            "The fee is below the current minimum."
        } else if s
            .funding
            .as_ref()
            .zip(amount)
            .is_some_and(|(f, n)| f.balance < n)
        {
            "The token balance is below this fee. Fund the account before continuing."
        } else if !input("removal-ack").checked() {
            "Acknowledge the exact target approval and fee."
        } else if s.journal.has_faults() || records.is_err() {
            "Resolve the saved-request storage problem before payment."
        } else if ready && allowed {
            "Submit explicitly to pay the fee and open a removal case."
        } else if ready {
            "Approve the exact fee, then check its receipt before submitting."
        } else {
            "Read the target, choose the fee and acknowledge the removal request. All checks repeat before signing."
        },
    );
}
pub(super) fn bind(a: &Rc<RefCell<App>>) -> std::result::Result<(), JsValue> {
    for id in [
        "removal-contract",
        "removal-case",
        "removal-fee",
        "removal-ack",
    ] {
        let state = a.clone();
        let cb = Closure::<dyn FnMut(web_sys::Event)>::new(move |_| {
            if state.borrow().busy {
                return;
            }
            let mut s = state.borrow_mut();
            s.epoch = s.epoch.wrapping_add(1);
            if matches!(id, "removal-contract" | "removal-case") {
                s.removal = None;
            }
            if id != "removal-ack" {
                input("removal-ack").set_checked(false);
            }
            drop(s);
            progress::render(&state);
        });
        el(id).add_event_listener_with_callback(
            if id == "removal-contract" || id == "removal-ack" {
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
