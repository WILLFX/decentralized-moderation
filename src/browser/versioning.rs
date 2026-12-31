//! Deployment identity and authority reads at the caller's existing block pin.
use crate::browser::{
    transport::{as_str, rpc},
    BrowserResult as Result,
};
use serde_json::{json, Value};
use std::future::Future;
use swarm_core::{
    moderator::{CaseInfo, Uint256},
    versioning as core, Deployment, ModeratorProfile,
};

async fn call(
    p: &ModeratorProfile,
    pin: &Value,
    target: &str,
    sig: &str,
    args: &str,
) -> Result<String> {
    Ok(as_str(
        &rpc(
            p,
            "eth_call",
            json!([{"to":target,
        "data":format!("{}{}",swarm_core::selector(sig),args)},pin]),
        )
        .await?,
    )?
    .into())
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
        read(
            "eth_call",
            json!([{"to":to,"data":format!("{}{}",swarm_core::selector(signature),args)},pin]),
        )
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
