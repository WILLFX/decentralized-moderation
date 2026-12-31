//! Deployment identity and authority reads at the caller's existing block pin.
use crate::browser::{
    transport::{as_str, quantity, rpc},
    BrowserResult as Result,
};
use serde_json::{json, Value};
use std::future::Future;
use swarm_core::{
    moderator::{
        decode_case, decode_outcome_recovery, decode_schedule, CaseInfo, OutcomeRecovery,
        PairSchedule, SourceBlock, Uint256,
    },
    versioning as core, Deployment, ModeratorProfile,
};

#[derive(Clone)]
pub(crate) struct Context<S = Value> {
    pub source: S,
    pub pin: Value,
    pub tag: String,
}

impl Context<SourceBlock> {
    pub(crate) fn at(source: SourceBlock) -> Self {
        Self {
            pin: json!({"blockHash":source.hash,"requireCanonical":true}),
            source,
            tag: "latest".into(),
        }
    }
}

pub(crate) async fn chain(profile: &ModeratorProfile) -> Result<()> {
    if quantity(as_str(&rpc(profile, "eth_chainId", json!([])).await?)?)?
        != profile.deployment.chain_id
    {
        return Err("SOURCE_CHAIN_CHANGED");
    }
    Ok(())
}

pub(crate) async fn canonical(p: &ModeratorProfile, source: &SourceBlock) -> Result<bool> {
    let tag = format!("0x{:x}", source.number);
    let block = rpc(p, "eth_getBlockByNumber", json!([tag, false])).await?;
    Ok(super::transport::parse_block(&block)? == *source)
}

pub(crate) fn call_params(to: &str, sig: &str, args: &str, pin: &Value) -> Value {
    json!([{"to":to,"data":format!("{}{}",swarm_core::selector(sig),args)},pin])
}

pub(crate) async fn view<S>(
    p: &ModeratorProfile,
    ctx: &Context<S>,
    target: &str,
    sig: &str,
    args: &str,
) -> Result<String> {
    call(p, &ctx.pin, target, sig, args).await
}

async fn call(
    p: &ModeratorProfile,
    pin: &Value,
    target: &str,
    sig: &str,
    args: &str,
) -> Result<String> {
    let raw = rpc(p, "eth_call", call_params(target, sig, args, pin)).await?;
    Ok(as_str(&raw)?.into())
}

pub(crate) async fn verify_context<S>(profile: &ModeratorProfile, ctx: &Context<S>) -> Result<()> {
    verify_deployment(
        &profile.deployment,
        &ctx.pin,
        |method, args| rpc(profile, method, args),
        None,
        |error, _| error,
    )
    .await
}

pub(crate) async fn begin_at(p: &ModeratorProfile, tag: &str) -> Result<Context> {
    if quantity(as_str(&rpc(p, "eth_chainId", json!([])).await?)?)? != p.deployment.chain_id {
        return Err("CHAIN_MISMATCH");
    }
    let source = rpc(p, "eth_getBlockByNumber", json!([tag, false])).await?;
    let block = super::transport::parse_block(&source)?;
    if tag != "latest" && quantity(tag)? != block.number {
        return Err("SOURCE_BLOCK_CHANGED");
    }
    let c = Context {
        pin: json!({"blockHash":source["hash"],"requireCanonical":true}),
        source,
        tag: tag.into(),
    };
    verify_context(p, &c).await?;
    Ok(c)
}

pub(crate) async fn finish(p: &ModeratorProfile, c: &Context) -> Result<()> {
    let b = rpc(
        p,
        "eth_getBlockByNumber",
        json!([c.source["number"], false]),
    )
    .await?;
    if ["number", "hash", "timestamp"]
        .iter()
        .any(|k| b[k] != c.source[k])
        || quantity(as_str(&rpc(p, "eth_chainId", json!([])).await?)?)? != p.deployment.chain_id
    {
        return Err("CHAIN_EVIDENCE_CHANGED");
    }
    Ok(())
}

pub(crate) async fn recovery<S>(
    p: &ModeratorProfile,
    ctx: &Context<S>,
    id: Uint256,
    c: &CaseInfo,
) -> Option<OutcomeRecovery> {
    if c.outcome_seed_block == 0 || !matches!(c.phase, 3 | 5 | 6) {
        return None;
    }
    let raw = view(
        p,
        ctx,
        &p.deployment.moderation.address,
        "outcomeRecoveryOf(uint256)",
        &id.abi(),
    )
    .await
    .ok()?;
    decode_outcome_recovery(&raw, c).ok()
}

pub(crate) async fn schedule<S>(
    p: &ModeratorProfile,
    c: &Context<S>,
    id: Uint256,
) -> Result<PairSchedule> {
    let d = &p.deployment.moderation.address;
    decode_schedule(&view(p, c, d, "pairScheduleOf(uint256)", &id.abi()).await?).map_err(|e| e.0)
}

pub(crate) async fn refund<S>(
    p: &ModeratorProfile,
    ctx: &Context<S>,
    id: Uint256,
) -> Result<Uint256> {
    let raw = view(
        p,
        ctx,
        &p.deployment.moderation.address,
        "refundOwed(uint256)",
        &id.abi(),
    )
    .await?;
    Uint256::hex(&raw).map_err(|e| e.0)
}

// Public reads fetch refund data only when registration needs the scheduled exception.
pub(crate) async fn registered<S>(
    p: &ModeratorProfile,
    ctx: &Context<S>,
    id: Uint256,
    timestamp: u64,
) -> Result<(CaseInfo, Option<String>, Option<(PairSchedule, Uint256)>)> {
    let d = &p.deployment.moderation.address;
    let c =
        decode_case(&view(p, ctx, d, "caseInfo(uint256)", &id.abi()).await?).map_err(|e| e.0)?;
    let data = if p.deployment.persistent.is_some() && core::needs_refund_evidence(&c) {
        Some((schedule(p, ctx, id).await?, refund(p, ctx, id).await?))
    } else {
        None
    };
    let evidence = data.as_ref().map(|(schedule, owed)| core::RefundEvidence {
        timestamp,
        schedule,
        owed: *owed,
    });
    let target = case(p, &ctx.pin, id, &c, evidence).await?;
    Ok((c, target, data))
}

/// The caller owns block selection, cancellation and the final canonical recheck.
/// Only semantic failures use the supplied mapping; read/response errors pass through.
pub(crate) async fn verify_deployment<F, Fut>(
    deployment: &Deployment,
    pin: &Value,
    read: F,
    max_runtime_length: Option<usize>,
    validation_error: impl Fn(&'static str, &'static str) -> &'static str,
) -> Result<()>
where
    F: Fn(&'static str, Value) -> Fut,
    Fut: Future<Output = Result<Value>>,
{
    let call = |to: &str, signature: &str, args: &str| {
        read("eth_call", call_params(to, signature, args, pin))
    };
    for contract in core::runtime_pins(deployment) {
        let raw = read("eth_getCode", json!([contract.address, pin])).await?;
        let code = as_str(&raw)?;
        if max_runtime_length.is_some_and(|limit| code.len() > limit) {
            return Err("INVALID_RUNTIME_LENGTH");
        }
        swarm_core::verify_runtime(contract, code)
            .map_err(|e| validation_error(e.0, "DEPLOYMENT_RUNTIME_MISMATCH"))?;
    }
    for link in swarm_core::link_checks(deployment) {
        let raw = call(&link.contract_address, link.signature, "").await?;
        swarm_core::verify_link(&link, as_str(&raw)?)
            .map_err(|e| validation_error(e.0, "DEPLOYMENT_LINK_MISMATCH"))?;
    }
    let version = call(&deployment.moderation.address, "guidelinesVersion()", "").await?;
    let version = as_str(&version)?;
    let hash = call(&deployment.moderation.address, "guidelinesHash()", "").await?;
    swarm_core::verify_guidelines(deployment, version, as_str(&hash)?)
        .map_err(|e| validation_error(e.0, "DEPLOYMENT_GUIDELINES_MISMATCH"))?;
    for check in core::word_checks(deployment).map_err(|e| e.0)? {
        let raw = call(&check.contract, check.signature, &check.args).await?;
        core::verify_word(&check, as_str(&raw)?).map_err(|e| e.0)?;
    }
    Ok(())
}
pub(crate) async fn case(
    p: &ModeratorProfile,
    pin: &Value,
    id: Uint256,
    c: &CaseInfo,
    refund: Option<core::RefundEvidence<'_>>,
) -> Result<Option<String>> {
    let Some(family) = &p.deployment.persistent else {
        return Ok(None);
    };
    let args = core::registration_args(&p.deployment.moderation.address, id).map_err(|e| e.0)?;
    let raw = call(
        p,
        pin,
        &family.authority.address,
        "registration(address,uint256)",
        &args,
    )
    .await?;
    core::verify_registration_at(&p.deployment, c, &raw, refund).map_err(|e| e.0)
}
pub(crate) async fn active_address(p: &ModeratorProfile, pin: &Value) -> Result<Option<String>> {
    let Some(family) = &p.deployment.persistent else {
        return Ok(None);
    };
    let raw = call(p, pin, &family.authority.address, "active()", "").await?;
    Ok(Some(swarm_core::decode_address(&raw).map_err(|e| e.0)?))
}
pub(crate) async fn require_active(p: &ModeratorProfile, pin: &Value) -> Result<()> {
    p.purpose.check_publication("submit").map_err(|e| e.0)?;
    if let Some(active) = active_address(p, pin).await? {
        if !active.eq_ignore_ascii_case(&p.deployment.moderation.address) {
            return Err("VERSION_CLOSED_TO_SUBMISSIONS");
        }
    }
    Ok(())
}
