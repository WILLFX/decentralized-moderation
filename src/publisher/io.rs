use crate::browser::{
    transport::{as_str, quantity, rpc},
    BrowserResult as Result,
};
use serde_json::{json, Value};
use swarm_core::moderator::{
    decode_bool, decode_case, decode_schedule, decode_topics, CaseInfo, PairSchedule, Uint256,
};
use swarm_core::publisher::Draft;
use swarm_core::versioning::{needs_refund_evidence, RefundEvidence};
use swarm_core::{selector, ModeratorProfile};
#[derive(Clone)]
pub(super) struct Context {
    pub source: Value,
    pub pin: Value,
}
pub(super) async fn view(
    p: &ModeratorProfile,
    c: &Context,
    to: &str,
    sig: &str,
    args: &str,
) -> Result<String> {
    Ok(as_str(
        &rpc(
            p,
            "eth_call",
            json!([{"to":to,"data":format!("{}{}",selector(sig),args)},c.pin]),
        )
        .await?,
    )?
    .into())
}
pub(super) async fn begin(p: &ModeratorProfile) -> Result<Context> {
    begin_at(p, "latest").await
}
async fn begin_at(p: &ModeratorProfile, tag: &str) -> Result<Context> {
    if quantity(as_str(&rpc(p, "eth_chainId", json!([])).await?)?)? != p.deployment.chain_id {
        return Err("CHAIN_MISMATCH");
    }
    let source = rpc(p, "eth_getBlockByNumber", json!([tag, false])).await?;
    let hash = as_str(&source["hash"])?;
    Uint256::hex(hash).map_err(|e| e.0)?;
    quantity(as_str(&source["number"])?)?;
    quantity(as_str(&source["timestamp"])?)?;
    if hash[2..].bytes().all(|b| b == b'0') {
        return Err("INVALID_BLOCK_HASH");
    }
    let c = Context {
        pin: json!({"blockHash":hash,"requireCanonical":true}),
        source,
    };
    crate::browser::versioning::verify_deployment(
        &p.deployment,
        &c.pin,
        |method, args| rpc(p, method, args),
        None,
        |error, _| error,
    )
    .await?;
    Ok(c)
}
pub(super) async fn finish(p: &ModeratorProfile, c: &Context) -> Result<()> {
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
fn amount(s: &str) -> Result<Uint256> {
    Uint256::hex(s).map_err(|e| e.0)
}
pub(super) async fn funds(
    p: &ModeratorProfile,
    c: &Context,
    account: &str,
) -> Result<(Uint256, Uint256, Uint256)> {
    let arg = format!("{:0>64}", &account[2..]);
    let d = &p.deployment;
    Ok((
        amount(&view(p, c, &d.moderation.address, "feeMin()", "").await?)?,
        amount(&view(p, c, &d.token.address, "balanceOf(address)", &arg).await?)?,
        amount(
            &view(
                p,
                c,
                &d.token.address,
                "allowance(address,address)",
                &format!("{}{:0>64}", arg, &d.moderation.address[2..]),
            )
            .await?,
        )?,
    ))
}
// A delisted entry can retain its origin. Only listed keys with the exact
// approval count towards removal scope, in the original topic order.
pub(super) async fn membership(
    p: &ModeratorProfile,
    ctx: &Context,
    case: &CaseInfo,
    topics: &[String],
    target: Option<(&str, Uint256)>,
) -> Result<(usize, Vec<String>)> {
    let index = &p.deployment.index.address;
    let mut listed = 0;
    let mut owned = Vec::new();
    for topic in topics.iter().take(case.topic_count as usize) {
        let args = format!("{}{}", &case.claim_key[2..], &topic[2..]);
        let raw = view(p, ctx, index, "isListed(bytes32,bytes32)", &args).await?;
        if !decode_bool(&raw).map_err(|_| "INVALID_MEMBERSHIP")? {
            continue;
        }
        listed += 1;
        if let Some((address, id)) = target.filter(|_| p.deployment.persistent.is_some()) {
            let key = swarm_core::search::pair_hash(&case.claim_key, topic).map_err(|e| e.0)?;
            let raw = view(p, ctx, index, "originOf(bytes32)", &key[2..]).await?;
            let origin =
                swarm_core::versioning::decode_origin(&p.deployment, &raw).map_err(|e| e.0)?;
            if origin.moderation.eq_ignore_ascii_case(address) && origin.case_id == id {
                owned.push(topic.clone());
            }
        }
    }
    Ok((listed, owned))
}

pub(super) struct CaseRead {
    pub case: CaseInfo,
    pub owed: Uint256,
    pub topics: Vec<String>,
    pub target: Option<String>,
    pub schedule: Option<PairSchedule>,
}

pub(super) async fn case(p: &ModeratorProfile, c: &Context, id: Uint256) -> Result<CaseRead> {
    let d = &p.deployment.moderation.address;
    let case =
        decode_case(&view(p, c, d, "caseInfo(uint256)", &id.abi()).await?).map_err(|e| e.0)?;
    let owed = amount(&view(p, c, d, "refundOwed(uint256)", &id.abi()).await?)?;
    let schedule = if p.deployment.persistent.is_some() && needs_refund_evidence(&case) {
        Some(
            decode_schedule(&view(p, c, d, "pairScheduleOf(uint256)", &id.abi()).await?)
                .map_err(|e| e.0)?,
        )
    } else {
        None
    };
    let timestamp = quantity(as_str(&c.source["timestamp"])?)?;
    let evidence = schedule.as_ref().map(|schedule| RefundEvidence {
        timestamp,
        schedule,
        owed,
    });
    let target = crate::browser::versioning::case(p, &c.pin, id, &case, evidence).await?;
    Ok(CaseRead {
        case,
        owed,
        topics: decode_topics(&view(p, c, d, "topicsOf(uint256)", &id.abi()).await?)
            .map_err(|e| e.0)?,
        target,
        schedule,
    })
}
pub(super) async fn upload(config: &Value, draft: &Draft, retry: bool) -> Result<()> {
    let method = if retry {
        "swarmRepublishDescription"
    } else {
        "swarmPublishDescription"
    };
    send_bytes(config, &draft.bytes, &draft.meta_hash, method).await
}
pub(super) async fn upload_bytes(config: &Value, bytes: &[u8], reference: &str) -> Result<()> {
    send_bytes(config, bytes, reference, "swarmUploadBytes").await
}
async fn send_bytes(config: &Value, bytes: &[u8], reference: &str, method: &str) -> Result<()> {
    if config["browser"] == true {
        let readback = super::storage::invoke(method, bytes, reference).await?;
        if readback != bytes {
            return Err("UPLOAD_CONTENT_MISMATCH");
        }
        return swarm_core::review::verify_reference(&readback, reference).map_err(|e| e.0);
    }
    let endpoint = config["endpoint"]
        .as_str()
        .ok_or("UPLOAD_CONFIG_REQUIRED")?;
    let url = swarm_core::review::resource_url(endpoint, "bytes", reference).map_err(|e| e.0)?;
    let post = url.rsplit_once('/').ok_or("INVALID_UPLOAD_ENDPOINT")?.0;
    let init = web_sys::RequestInit::new();
    init.set_method("POST");
    let data = js_sys::Uint8Array::from(bytes);
    init.set_body(data.as_ref());
    let h = web_sys::Headers::new().map_err(|_| "UPLOAD_FAILED")?;
    for (k, v) in [
        ("Content-Type", "application/octet-stream"),
        (
            "swarm-postage-batch-id",
            config["postageBatchId"].as_str().ok_or("INVALID_BATCH")?,
        ),
        ("swarm-encrypt", "false"),
        ("swarm-redundancy-level", "0"),
        ("swarm-act", "false"),
        ("swarm-deferred-upload", "false"),
    ] {
        h.set(k, v).map_err(|_| "UPLOAD_FAILED")?;
    }
    if let Some(auth) = config["authorization"].as_str() {
        h.set("Authorization", auth).map_err(|_| "UPLOAD_FAILED")?;
    }
    init.set_headers(h.as_ref());
    let (status, raw) =
        crate::browser::transport::fetch_with_status(post, &init, 16 * 1024, 60000).await?;
    if status != 201 {
        return Err("UPLOAD_HTTP_ERROR");
    }
    let result: Value = serde_json::from_slice(&raw).map_err(|_| "INVALID_UPLOAD_RESPONSE")?;
    if result["reference"]
        .as_str()
        .map(|s| format!("0x{}", s.to_ascii_lowercase()))
        != Some(reference.to_owned())
    {
        return Err("UPLOAD_REFERENCE_MISMATCH");
    }
    verify_upload(config, bytes, reference)
        .await
        .map_err(|code| {
            if code == "UPLOAD_CONTENT_MISMATCH" {
                code
            } else {
                "READBACK_UNAVAILABLE"
            }
        })
}
pub(super) async fn verify_upload(config: &Value, bytes: &[u8], reference: &str) -> Result<()> {
    if config["browser"] == true {
        let readback = super::storage::invoke("swarmVerifyUpload", bytes, reference).await?;
        if readback != bytes {
            return Err("UPLOAD_CONTENT_MISMATCH");
        }
        return swarm_core::review::verify_reference(&readback, reference).map_err(|e| e.0);
    }
    let endpoint = config["endpoint"]
        .as_str()
        .ok_or("UPLOAD_CONFIG_REQUIRED")?;
    let url = swarm_core::review::resource_url(endpoint, "bytes", reference).map_err(|e| e.0)?;
    let get = web_sys::RequestInit::new();
    let read_headers = web_sys::Headers::new().map_err(|_| "UPLOAD_FAILED")?;
    read_headers
        .set("Accept", "application/octet-stream")
        .map_err(|_| "UPLOAD_FAILED")?;
    read_headers
        .set("swarm-redundancy-level", "0")
        .map_err(|_| "UPLOAD_FAILED")?;
    if let Some(auth) = config["authorization"].as_str() {
        read_headers
            .set("Authorization", auth)
            .map_err(|_| "UPLOAD_FAILED")?;
    }
    get.set_headers(read_headers.as_ref());
    let (status, readback) = crate::browser::transport::fetch_with_status(
        &url,
        &get,
        swarm_core::review::MAX_REVIEW_BYTES,
        60000,
    )
    .await?;
    if status != 200 {
        return Err("READBACK_UNAVAILABLE");
    }
    if readback != bytes {
        return Err("UPLOAD_CONTENT_MISMATCH");
    }
    Ok(())
}
pub(super) async fn content_bytes(config: &Value, reference: &str) -> Result<Vec<u8>> {
    let endpoint = config["endpoint"]
        .as_str()
        .ok_or("UPLOAD_CONFIG_REQUIRED")?;
    let url = swarm_core::review::resource_url(endpoint, "bytes", reference).map_err(|e| e.0)?;
    let init = web_sys::RequestInit::new();
    let h = web_sys::Headers::new().map_err(|_| "RESOURCE_READ_FAILED")?;
    h.set("Accept", "application/octet-stream")
        .map_err(|_| "RESOURCE_READ_FAILED")?;
    h.set("swarm-redundancy-level", "0")
        .map_err(|_| "RESOURCE_READ_FAILED")?;
    if let Some(auth) = config["authorization"].as_str() {
        h.set("Authorization", auth)
            .map_err(|_| "RESOURCE_READ_FAILED")?;
    }
    init.set_headers(h.as_ref());
    crate::browser::transport::fetch(&url, &init, swarm_core::review::MAX_REVIEW_BYTES).await
}
pub(super) async fn submission_receipt(
    p: &ModeratorProfile,
    receipt: &Value,
    intent: &Value,
    who: &str,
) -> Result<Uint256> {
    let block = rpc(
        p,
        "eth_getBlockByNumber",
        json!([receipt["blockNumber"], false]),
    )
    .await?;
    if block["hash"] != receipt["blockHash"] || block["number"] != receipt["blockNumber"] {
        return Err("RECEIPT_BLOCK_CHANGED");
    }
    let ctx = begin_at(p, as_str(&receipt["blockNumber"])?).await?;
    if ctx.source["hash"] != receipt["blockHash"] {
        return Err("RECEIPT_BLOCK_CHANGED");
    }
    let logs = receipt["logs"].as_array().ok_or("INVALID_RECEIPT")?;
    if logs.len() > 512 {
        return Err("RECEIPT_LOG_LIMIT");
    }
    let removing = super::removal::is_intent(intent);
    let signature = swarm_core::keccak256_hex(if removing {
        b"RemovalSubmitted(uint256,uint256,address)"
    } else {
        b"Submitted(uint256,address,bytes32)"
    });
    let mut found = None;
    for l in logs {
        if !l["address"]
            .as_str()
            .is_some_and(|s| s.eq_ignore_ascii_case(&p.deployment.moderation.address))
            || l["topics"][0] != signature
        {
            continue;
        }
        if found.is_some()
            || l["removed"] == true
            || l["topics"].as_array().map(Vec::len) != Some(if removing { 4 } else { 3 })
            || l["blockHash"] != receipt["blockHash"]
            || l["transactionHash"] != receipt["transactionHash"]
        {
            return Err("INVALID_SUBMITTED_EVENT");
        }
        let id = Uint256::hex(as_str(&l["topics"][1])?).map_err(|e| e.0)?;
        if id == Uint256::ZERO {
            return Err("INVALID_SUBMITTED_EVENT");
        }
        if removing {
            if Uint256::hex(as_str(&l["topics"][2])?).map_err(|e| e.0)?
                != Uint256::decimal(as_str(&intent["targetCaseId"])?).map_err(|e| e.0)?
                || !as_str(&l["topics"][3])?.eq_ignore_ascii_case(&format!("0x{:0>64}", &who[2..]))
                || l["data"] != "0x"
            {
                return Err("SUBMISSION_MISMATCH");
            }
        } else if !as_str(&l["topics"][2])?.eq_ignore_ascii_case(&format!("0x{:0>64}", &who[2..])) {
            return Err("SUBMISSION_MISMATCH");
        }
        let mut bytes = hex::decode(
            as_str(&intent["contentHash"])?
                .strip_prefix("0x")
                .ok_or("INVALID_INTENT")?,
        )
        .map_err(|_| "INVALID_INTENT")?;
        bytes.extend(
            hex::decode(
                as_str(&intent["metaHash"])?
                    .strip_prefix("0x")
                    .ok_or("INVALID_INTENT")?,
            )
            .map_err(|_| "INVALID_INTENT")?,
        );
        let claim = swarm_core::keccak256_hex(&bytes);
        if !removing && l["data"] != claim {
            return Err("SUBMISSION_MISMATCH");
        }
        let CaseRead {
            case: c,
            topics,
            target,
            ..
        } = case(p, &ctx, id).await?;
        if !super::publications::matches(&c, &topics, intent, who)
            || c.pot != swarm_core::publisher::fee(as_str(&intent["fee"])?).map_err(|e| e.0)?
        {
            return Err("SUBMISSION_MISMATCH");
        }
        super::removal::verify_target(target.as_deref(), intent)?;
        if removing {
            let cross =
                swarm_core::keccak256_hex(b"CrossVersionRemovalSubmitted(uint256,address,uint256)");
            let events =
                logs.iter()
                    .filter(|e| {
                        e["address"].as_str().is_some_and(|v| {
                            v.eq_ignore_ascii_case(&p.deployment.moderation.address)
                        }) && e["topics"][0] == cross
                    })
                    .collect::<Vec<_>>();
            if events.len() != 1 {
                return Err("SUBMISSION_MISMATCH");
            }
            let e = events[0];
            if e["removed"] == true
                || e["topics"].as_array().map(Vec::len) != Some(4)
                || e["data"] != "0x"
                || e["blockHash"] != receipt["blockHash"]
                || e["transactionHash"] != receipt["transactionHash"]
                || Uint256::hex(as_str(&e["topics"][1])?).map_err(|e| e.0)? != id
                || !as_str(&e["topics"][2])?.eq_ignore_ascii_case(&format!(
                    "0x{}",
                    swarm_core::versioning::address_word(as_str(&intent["targetModeration"])?)
                        .map_err(|e| e.0)?
                ))
                || Uint256::hex(as_str(&e["topics"][3])?).map_err(|e| e.0)? != c.target_case_id
            {
                return Err("SUBMISSION_MISMATCH");
            }
        }
        found = Some(id);
    }
    finish(p, &ctx).await?;
    found.ok_or("SUBMITTED_EVENT_MISSING")
}
