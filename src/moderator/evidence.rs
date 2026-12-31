//! Canonical-block-pinned moderator evidence and authenticated review documents.
use crate::browser::{
    transport::{as_str, fetch, parse_block as source, quantity, rpc},
    BrowserResult as Result,
};
use serde_json::{json, Value};
use std::collections::BTreeSet;
use swarm_core::moderator::*;
use swarm_core::review::{parse_metadata, verify_guideline_bytes, Metadata, MAX_REVIEW_BYTES};
use swarm_core::versioning::{needs_refund_evidence, RefundEvidence};
use swarm_core::{selector, ModeratorProfile};
use web_sys::RequestInit;

#[derive(Clone, Debug)]
pub(crate) struct ModeratorFunds {
    pub stake_amount: Uint256,
    pub balance: Uint256,
    pub allowance: Uint256,
}
#[derive(Clone, Debug)]
pub(crate) struct ModeratorEvidence {
    pub source: SourceBlock,
    pub moderator: StakeInfo,
    pub funds: ModeratorFunds,
}
#[derive(Clone, Debug)]
pub(crate) struct CaseEvidence {
    pub snapshot: CaseSnapshot,
    pub topics: Vec<String>,
    pub eligibility: Eligibility,
    pub eligibility_schedule: Option<EligibilitySchedule>,
    pub stake_established: Option<bool>,
    pub funds: ModeratorFunds,
    pub challenge_bound: bool,
    pub reveal_schedule: Option<RevealSchedule>,
    pub target_moderation: Option<String>,
    // Presentation only. Signing and reveal reads leave this unset.
    pub removal_status: Option<Result<Vec<RemovalTopic>>>,
}
#[derive(Clone, Debug)]
pub(crate) struct RemovalTopic {
    pub key: String,
    pub origin: Option<swarm_core::versioning::Origin>,
}
#[derive(Clone)]
pub(crate) struct PublicCase {
    pub id: Uint256,
    pub case: CaseInfo,
    pub topics: Vec<String>,
    pub source: SourceBlock,
    pub target_moderation: Option<String>,
}
pub(crate) struct CasePage {
    pub cases: Vec<Opportunity>,
    pub next_cursor: Option<Uint256>,
    pub checked: Vec<Uint256>,
    pub failed: BTreeSet<Uint256>,
}
#[derive(Clone)]
pub(crate) struct VerifiedReview {
    pub metadata: Option<Metadata>,
    pub metadata_error: Option<&'static str>,
    pub guidelines_text: Option<String>,
    pub guidelines_error: Option<&'static str>,
}
struct Context {
    source: SourceBlock,
    tag: String,
    pin: Value,
}

async fn chain(profile: &ModeratorProfile) -> Result<()> {
    if quantity(as_str(&rpc(profile, "eth_chainId", json!([])).await?)?)?
        != profile.deployment.chain_id
    {
        return Err("SOURCE_CHAIN_CHANGED");
    }
    Ok(())
}
async fn view(
    profile: &ModeratorProfile,
    ctx: &Context,
    target: &str,
    signature: &str,
    args: &str,
) -> Result<String> {
    Ok(as_str(
        &rpc(
            profile,
            "eth_call",
            json!([{"to":target,"data":format!("{}{}",selector(signature),args)},ctx.pin]),
        )
        .await?,
    )?
    .into())
}
async fn begin(profile: &ModeratorProfile, tag: &str) -> Result<Context> {
    let ctx = select_context(profile, tag).await?;
    verify_context(profile, &ctx).await?;
    Ok(ctx)
}
// Only classify the tagged header lookup. Chain, canonicality and contract
// verification failures retain their own errors.
fn tagged_header(
    tag: &str,
    response: Result<Value>,
    expected: Option<&SourceBlock>,
) -> Result<SourceBlock> {
    let block = response.and_then(|raw| source(&raw)).map_err(|error| {
        if tag == "finalized" {
            "FINALIZED_HEADER_UNAVAILABLE"
        } else {
            error
        }
    })?;
    if expected.is_some_and(|previous| previous != &block) {
        return Err("FINALIZED_TAG_CHANGED");
    }
    Ok(block)
}
async fn select_context(profile: &ModeratorProfile, tag: &str) -> Result<Context> {
    if !["latest", "finalized"].contains(&tag) {
        return Err("INVALID_BLOCK_TAG");
    }
    chain(profile).await?;
    let raw_source = rpc(profile, "eth_getBlockByNumber", json!([tag, false])).await;
    let block = tagged_header(tag, raw_source, None)?;
    let ctx = Context {
        pin: json!({"blockHash":block.hash,"requireCanonical":true}),
        source: block,
        tag: tag.into(),
    };
    Ok(ctx)
}
async fn verify_context(profile: &ModeratorProfile, ctx: &Context) -> Result<()> {
    crate::browser::versioning::verify_deployment(
        &profile.deployment,
        &ctx.pin,
        |method, args| rpc(profile, method, args),
        None,
        |error, _| error,
    )
    .await
}
async fn finish(profile: &ModeratorProfile, ctx: &Context) -> Result<()> {
    let number = json!(format!("0x{:x}", ctx.source.number));
    let canonical = rpc(profile, "eth_getBlockByNumber", json!([number, false])).await?;
    if source(&canonical)? != ctx.source {
        return Err("SOURCE_BLOCK_CHANGED");
    }
    if ctx.tag == "finalized" {
        let header = rpc(profile, "eth_getBlockByNumber", json!(["finalized", false])).await;
        tagged_header(&ctx.tag, header, Some(&ctx.source))?;
    }
    chain(profile).await
}
fn address_word(voter: &str) -> Result<String> {
    if voter.len() != 42
        || !voter.starts_with("0x")
        || !voter[2..].bytes().all(|b| b.is_ascii_hexdigit())
        || voter[2..].bytes().all(|b| b == b'0')
    {
        return Err("INVALID_ACCOUNT");
    }
    Ok(format!("{:0>64}", &voter[2..]))
}
fn account_calls(profile: &ModeratorProfile, pin: &Value, voter: &str) -> Result<[Value; 4]> {
    let addr = address_word(voter)?;
    let d = &profile.deployment;
    let registry = address_word(&d.stakes.address)?;
    Ok([
        call_params(&d.stakes.address, "infoOf(address)", &addr, pin),
        call_params(&d.stakes.address, "stakeAmount()", "", pin),
        call_params(&d.token.address, "balanceOf(address)", &addr, pin),
        call_params(
            &d.token.address,
            "allowance(address,address)",
            &format!("{addr}{registry}"),
            pin,
        ),
    ])
}
fn call_params(to: &str, sig: &str, args: &str, pin: &Value) -> Value {
    json!([{"to":to,"data":format!("{}{}",selector(sig),args)},pin])
}
async fn moderator_at(
    profile: &ModeratorProfile,
    ctx: &Context,
    voter: &str,
) -> Result<(StakeInfo, ModeratorFunds)> {
    let calls = account_calls(profile, &ctx.pin, voter)?;
    let reads = futures_util::future::join_all(
        calls.into_iter().map(|args| rpc(profile, "eth_call", args)),
    )
    .await;
    decode_account(&reads.into_iter().collect::<Result<Vec<_>>>()?)
}
fn decode_account(reads: &[Value]) -> Result<(StakeInfo, ModeratorFunds)> {
    let [info, required, available, approved] = reads else {
        return Err("INVALID_RPC_RESPONSE");
    };
    let moderator = decode_stake(as_str(info)?).map_err(|e| e.0)?;
    let stake_amount = Uint256::hex(as_str(required)?).map_err(|e| e.0)?;
    let balance = Uint256::hex(as_str(available)?).map_err(|e| e.0)?;
    let allowance = Uint256::hex(as_str(approved)?).map_err(|e| e.0)?;
    Ok((
        moderator,
        ModeratorFunds {
            stake_amount,
            balance,
            allowance,
        },
    ))
}
// Runtime identities of the published deployments predating both capabilities.
// Use only after verify_context has authenticated the deployed runtime against
// this pin. An unknown runtime or an RPC failure is not a legacy indication.
fn verified_legacy(profile: &ModeratorProfile) -> bool {
    [
        "0xbe4dda889e57d03811dd32244dd6b7f8ab374b69eb2733f9b8f39f14ebc46f41", // current Chiado
        "0xdfcd6bce50196ad9b1a792117a7e1c71fad604a7b84e123653845d2b73a772e5", // earlier workflow
        "0x00f92d5f74280b34e8b430d6ff370537b7022e6491454d71f977e860c471f5cf", // first persistent family
        "0x0ad954b0110a531341194753f11c0d8fb0cd10c3d2c50b11a548bff87e14e7f8", // fixed-link MVP
    ]
    .iter()
    .any(|hash| {
        profile
            .deployment
            .moderation
            .code_hash
            .eq_ignore_ascii_case(hash)
    })
}

fn topic_values(case: &CaseInfo, raw: &str) -> Result<Vec<String>> {
    let topics = decode_topics(raw).map_err(|e| e.0)?;
    if !(1..=5).contains(&case.topic_count) {
        return Err("INVALID_CASE_TOPICS");
    }
    Ok(topics[..case.topic_count as usize].to_vec())
}
fn needs_floor(c: &CaseInfo) -> bool {
    c.challenges == 0 && matches!(c.phase, 1 | 2)
}
async fn read_floor(p: &ModeratorProfile, ctx: &Context) -> InitialCommitteeRule {
    if verified_legacy(p) {
        return InitialCommitteeRule::Legacy;
    }
    view(
        p,
        ctx,
        &p.deployment.moderation.address,
        "initialCommitteeRevealFloor()",
        "",
    )
    .await
    .ok()
    .filter(|v| v.len() == 66)
    .and_then(|v| Uint256::hex(&v).ok())
    .filter(|v| *v != Uint256::ZERO)
    .map(InitialCommitteeRule::Minimum)
    .unwrap_or(InitialCommitteeRule::Unknown)
}
fn snapshot(
    ctx: &Context,
    id: Uint256,
    case: CaseInfo,
    moderator: StakeInfo,
    floor: InitialCommitteeRule,
    raw: [&str; 3],
) -> Result<CaseSnapshot> {
    Ok(CaseSnapshot {
        initial_committee_floor: if needs_floor(&case) {
            floor
        } else {
            InitialCommitteeRule::Legacy
        },
        case_id: id,
        source: ctx.source.clone(),
        case,
        moderator,
        vote: decode_vote(raw[0]).map_err(|e| e.0)?,
        schedule: decode_schedule(raw[1]).map_err(|e| e.0)?,
        refund_owed: Uint256::hex(raw[2]).map_err(|e| e.0)?,
        outcome_recovery: None,
    })
}
fn refund_evidence(s: &CaseSnapshot) -> Result<Option<RefundEvidence<'_>>> {
    if !needs_refund_evidence(&s.case) {
        return Ok(None);
    }
    let v = &s.vote;
    if Uint256::hex(&v.commitment).map_err(|e| e.0)? != Uint256::ZERO
        || v.committee != 0
        || v.round != 0
        || v.revealed != 0
        || v.settled
    {
        return Err("CASE_VERSION_MISMATCH");
    }
    Ok(Some(RefundEvidence {
        timestamp: s.source.timestamp,
        schedule: &s.schedule,
        owed: s.refund_owed,
    }))
}

async fn case_at(
    profile: &ModeratorProfile,
    ctx: &Context,
    voter: &str,
    id: Uint256,
    moderator: StakeInfo,
    funds: ModeratorFunds,
) -> Result<CaseEvidence> {
    if id == Uint256::ZERO {
        return Err("INVALID_CASE_ID");
    }
    let target = &profile.deployment.moderation.address;
    let args = id.abi();
    let voter_args = format!("{args}{}", address_word(voter)?);
    let mut reads = futures_util::future::join_all([
        view(profile, ctx, target, "caseInfo(uint256)", &args),
        view(profile, ctx, target, "voteOf(uint256,address)", &voter_args),
        view(profile, ctx, target, "pairScheduleOf(uint256)", &args),
        view(profile, ctx, target, "topicsOf(uint256)", &args),
        view(profile, ctx, target, "refundOwed(uint256)", &args),
    ])
    .await
    .into_iter();
    let case = decode_case(&reads.next().unwrap()?).map_err(|e| e.0)?;
    let vote = reads.next().unwrap()?;
    let schedule = reads.next().unwrap()?;
    let topics = topic_values(&case, &reads.next().unwrap()?)?;
    let refund = reads.next().unwrap()?;
    // Never add a capability/history read to the successful reveal path.
    let outcome_recovery = if case.outcome_seed_block != 0 && [3, 5, 6].contains(&case.phase) {
        view(profile, ctx, target, "outcomeRecoveryOf(uint256)", &args)
            .await
            .ok()
            .and_then(|raw| decode_outcome_recovery(&raw, &case).ok())
    } else {
        None
    };
    let floor = if needs_floor(&case) {
        read_floor(profile, ctx).await
    } else {
        InitialCommitteeRule::Legacy
    };
    let mut snapshot = snapshot(ctx, id, case, moderator, floor, [&vote, &schedule, &refund])?;
    let target_moderation = crate::browser::versioning::case(
        profile,
        &ctx.pin,
        id,
        &snapshot.case,
        refund_evidence(&snapshot)?,
    )
    .await?;
    snapshot.outcome_recovery = outcome_recovery;
    let eligibility = if committee_at(&snapshot).is_none() {
        Eligibility::NotOpen
    } else {
        match view(
            profile,
            ctx,
            target,
            "isEligible(uint256,address)",
            &format!("{args}{}", address_word(voter)?),
        )
        .await
        {
            Ok(raw) => {
                if decode_bool(&raw).map_err(|e| e.0)? {
                    Eligibility::Selected
                } else {
                    Eligibility::NotSelected
                }
            }
            Err("SEED_UNAVAILABLE") => Eligibility::SeedUnavailable,
            Err(e) => return Err(e),
        }
    };
    // Optional display capability for newer deployments. Never add reads to reveal.
    let eligibility_schedule = if let Some(committee) = committee_at(&snapshot) {
        match view(
            profile,
            ctx,
            target,
            "eligibilityScheduleOf(uint256,uint8)",
            &format!("{args}{}", Uint256::from_u64(committee.into()).abi()),
        )
        .await
        {
            Ok(raw) => decode_eligibility_schedule(&raw, &snapshot, committee).ok(),
            Err(_) => None,
        }
    } else {
        None
    };
    // Optional explanation, never a substitute for isEligible or the commit guard.
    // Legacy deployments need no new capability, and reveal-phase reads skip this.
    let stake_established = if committee_at(&snapshot).is_some() {
        view(
            profile,
            ctx,
            target,
            "stakeEstablishedFor(uint256,address)",
            &format!("{args}{}", address_word(voter)?),
        )
        .await
        .ok()
        .and_then(|raw| decode_bool(&raw).ok())
    } else {
        None
    };
    let challenge_bound = if snapshot.case.phase == 4 {
        view(profile, ctx, target, "challengeIntentVersion()", "")
            .await
            .is_ok_and(|raw| challenge_intent_supported(&raw))
    } else {
        false
    };
    Ok(CaseEvidence {
        reveal_schedule: None,
        removal_status: None,
        target_moderation,
        challenge_bound,
        snapshot,
        topics,
        eligibility,
        eligibility_schedule,
        stake_established,
        funds,
    })
}
/// Commitment-only capability read. Reveal reads never take this path.
/// The marker and case evidence share a runtime-authenticated canonical block.
/// A polling hint only, never evidence for signing or a replacement snapshot.
/// Unchanged data keeps the prior full-verification timestamp. Changes, timing
/// boundaries, reorgs and a two-minute age limit request the normal full read.
pub(crate) async fn case_changed(
    profile: &ModeratorProfile,
    voter: &str,
    previous: &CaseEvidence,
) -> Result<bool> {
    let ctx = select_context(profile, "latest").await?;
    let old = &previous.snapshot;
    let prior = rpc(
        profile,
        "eth_getBlockByNumber",
        json!([format!("0x{:x}", old.source.number), false]),
    )
    .await?;
    if source(&prior)? != old.source {
        finish(profile, &ctx).await?;
        return Ok(true);
    }
    let id = old.case_id.abi();
    let voter = address_word(voter)?;
    let mut reads = futures_util::future::join_all([
        view(
            profile,
            &ctx,
            &profile.deployment.moderation.address,
            "caseInfo(uint256)",
            &id,
        ),
        view(
            profile,
            &ctx,
            &profile.deployment.moderation.address,
            "voteOf(uint256,address)",
            &format!("{id}{voter}"),
        ),
        view(
            profile,
            &ctx,
            &profile.deployment.moderation.address,
            "pairScheduleOf(uint256)",
            &id,
        ),
        view(
            profile,
            &ctx,
            &profile.deployment.stakes.address,
            "infoOf(address)",
            &voter,
        ),
        view(
            profile,
            &ctx,
            &profile.deployment.moderation.address,
            "refundOwed(uint256)",
            &id,
        ),
    ])
    .await
    .into_iter();
    let stake_changed = if let Some(previous) = previous.stake_established {
        let raw = view(
            profile,
            &ctx,
            &profile.deployment.moderation.address,
            "stakeEstablishedFor(uint256,address)",
            &format!("{id}{voter}"),
        )
        .await?;
        decode_bool(&raw).map_err(|e| e.0)? != previous
    } else {
        false
    };
    let changed = stake_changed
        || decode_case(&reads.next().unwrap()?).map_err(|e| e.0)? != old.case
        || decode_vote(&reads.next().unwrap()?).map_err(|e| e.0)? != old.vote
        || decode_schedule(&reads.next().unwrap()?).map_err(|e| e.0)? != old.schedule
        || decode_stake(&reads.next().unwrap()?).map_err(|e| e.0)? != old.moderator
        || Uint256::hex(&reads.next().unwrap()?).map_err(|e| e.0)? != old.refund_owed;
    let crossed_time = [
        old.case.phase_deadline,
        old.schedule.deadline_a,
        old.schedule.deadline_b,
        old.moderator.frozen_until,
        previous
            .eligibility_schedule
            .as_ref()
            .map_or(0, |s| s.next_widen_at),
    ]
    .into_iter()
    .any(|at| at > old.source.timestamp && at <= ctx.source.timestamp);
    let crossed_seed = [
        old.case.seed_block_a,
        old.case.seed_block_b,
        old.case.outcome_seed_block,
    ]
    .into_iter()
    .any(|at| old.source.number <= at && ctx.source.number > at);
    finish(profile, &ctx).await?;
    Ok(changed
        || crossed_time
        || crossed_seed
        || ctx.source.timestamp.saturating_sub(old.source.timestamp) >= 120)
}

pub(crate) async fn read_commit_case(
    profile: &ModeratorProfile,
    voter: &str,
    id: Uint256,
) -> Result<(CaseEvidence, bool)> {
    address_word(voter)?;
    let ctx = begin(profile, "latest").await?;
    let (m, f) = moderator_at(profile, &ctx, voter).await?;
    let evidence = case_at(profile, &ctx, voter, id, m, f).await?;
    let bound = if verified_legacy(profile) {
        false
    } else {
        let raw = view(
            profile,
            &ctx,
            &profile.deployment.moderation.address,
            "commitIntentVersion()",
            "",
        )
        .await
        .map_err(|_| "COMMIT_CAPABILITY_UNKNOWN")?;
        if raw.len() != 66 {
            return Err("COMMIT_CAPABILITY_UNKNOWN");
        }
        let version = Uint256::hex(&raw).map_err(|_| "COMMIT_CAPABILITY_UNKNOWN")?;
        if version != Uint256::from_u64(1) {
            return Err("COMMIT_CAPABILITY_UNSUPPORTED");
        }
        true
    };
    finish(profile, &ctx).await?;
    Ok((evidence, bound))
}

pub(crate) async fn read_case(
    profile: &ModeratorProfile,
    voter: &str,
    id: Uint256,
    tag: &str,
) -> Result<CaseEvidence> {
    address_word(voter)?;
    let ctx = select_context(profile, tag).await?;
    let mut evidence = read_case_at(profile, voter, id, &ctx).await?;
    // Display-only scheduling is not queried by read_reveal_pair or either guard.
    if [1, 2].contains(&evidence.snapshot.case.phase) {
        if let Ok(raw) = view(
            profile,
            &ctx,
            &profile.deployment.moderation.address,
            "revealScheduleOf(uint256)",
            &id.abi(),
        )
        .await
        {
            evidence.reveal_schedule = decode_reveal_schedule(&raw, &evidence.snapshot)
                .ok()
                .flatten();
        }
        finish(profile, &ctx).await?;
    }
    Ok(evidence)
}
async fn read_case_at(
    profile: &ModeratorProfile,
    voter: &str,
    id: Uint256,
    ctx: &Context,
) -> Result<CaseEvidence> {
    verify_context(profile, ctx).await?;
    let (m, f) = moderator_at(profile, ctx, voter).await?;
    let result = case_at(profile, ctx, voter, id, m, f).await?;
    finish(profile, ctx).await?;
    Ok(result)
}
/// Advisory ownership at the selected case's authenticated block. Only explicit
/// review/follow-up calls use this; never add it to read_case or reveal guards.
pub(crate) async fn read_removal_status(
    profile: &ModeratorProfile,
    e: &CaseEvidence,
) -> Result<Vec<RemovalTopic>> {
    if e.snapshot.case.action_type != 1
        || profile.deployment.persistent.is_none()
        || e.target_moderation.is_none()
    {
        return Err("REMOVAL_ORIGIN_UNAVAILABLE");
    }
    let block = &e.snapshot.source;
    let ctx = Context {
        source: block.clone(),
        pin: json!({"blockHash":block.hash,"requireCanonical":true}),
        tag: "latest".into(),
    };
    let rows = futures_util::future::join_all(e.topics.iter().map(|topic| async {
        let index = &profile.deployment.index.address;
        let listed = decode_bool(
            &view(
                profile,
                &ctx,
                index,
                "isListed(bytes32,bytes32)",
                &format!("{}{}", &e.snapshot.case.claim_key[2..], &topic[2..]),
            )
            .await?,
        )
        .map_err(|err| err.0)?;
        let origin = if listed {
            let key = swarm_core::search::pair_hash(&e.snapshot.case.claim_key, topic)
                .map_err(|err| err.0)?;
            let raw = view(profile, &ctx, index, "originOf(bytes32)", &key[2..]).await?;
            Some(
                swarm_core::versioning::decode_origin(&profile.deployment, &raw)
                    .map_err(|err| err.0)?,
            )
        } else {
            None
        };
        Ok(RemovalTopic {
            key: topic.clone(),
            origin,
        })
    }))
    .await;
    // A changed canonical source is not a recoverable display-only failure.
    finish(profile, &ctx).await?;
    rows.into_iter().collect()
}

pub(crate) async fn read_reveal_pair(
    profile: &ModeratorProfile,
    voter: &str,
    id: Uint256,
) -> Result<(CaseEvidence, CaseEvidence)> {
    address_word(voter)?;
    // Select headers in order so a delayed finalized lookup cannot overtake
    // an earlier latest sample. Verification/body reads remain concurrent.
    let finalized = select_context(profile, "finalized").await?;
    let latest = select_context(profile, "latest").await?;
    let (finalized, latest) = futures_util::future::join(
        read_case_at(profile, voter, id, &finalized),
        read_case_at(profile, voter, id, &latest),
    )
    .await;
    Ok((finalized?, latest?))
}
// Only read-only methods are admitted. Responses may be reordered, never
// duplicated, omitted or substituted for a different request.
async fn stake_batch(profile: &ModeratorProfile, calls: &[(&str, Value)]) -> Result<Vec<Value>> {
    batch_items(profile, calls).await?.into_iter().collect()
}
async fn batch_items(
    profile: &ModeratorProfile,
    calls: &[(&str, Value)],
) -> Result<Vec<Result<Value>>> {
    let mut batch = Vec::with_capacity(calls.len());
    for (id, (method, params)) in calls.iter().enumerate() {
        if !matches!(
            *method,
            "eth_chainId" | "eth_getBlockByNumber" | "eth_getCode" | "eth_call"
        ) {
            return Err("READ_METHOD_REQUIRED");
        }
        batch.push(json!({"jsonrpc":"2.0","id":id+1,"method":method,"params":params}));
    }
    let init = RequestInit::new();
    init.set_method("POST");
    init.set_body(
        &serde_json::to_string(&batch)
            .map_err(|_| "INVALID_RPC_REQUEST")?
            .into(),
    );
    let headers = web_sys::Headers::new().map_err(|_| "RESOURCE_READ_FAILED")?;
    headers
        .set("Content-Type", "application/json")
        .map_err(|_| "RESOURCE_READ_FAILED")?;
    init.set_headers(&headers);
    // A dropped CORS preflight can reject fetch before any RPC response.
    // Retry only this read-only batch, with the same body and remaining time.
    let read = |ms| {
        crate::browser::transport::fetch_with_status(&profile.rpc_url, &init, 2 * 1024 * 1024, ms)
    };
    let timer = web_sys::window()
        .and_then(|w| w.performance())
        .map(|p| (p.now() + 8000.0, p));
    let (_, bytes) = match read(8000).await {
        Err("RESOURCE_READ_FAILED") => {
            let (deadline, clock) = timer.ok_or("RESOURCE_READ_FAILED")?;
            let remaining = (deadline - clock.now()) as i32;
            if remaining < 1 {
                return Err("RESOURCE_READ_FAILED");
            }
            read(remaining).await?
        }
        result => result?,
    };
    let rows: Vec<Value> = serde_json::from_slice(&bytes).map_err(|_| "INVALID_RPC_RESPONSE")?;
    if rows.len() != calls.len() {
        return Err("INVALID_RPC_RESPONSE");
    }
    let mut ordered = vec![None; calls.len()];
    for mut row in rows {
        let slot = row["id"]
            .as_u64()
            .and_then(|id| id.checked_sub(1))
            .and_then(|id| usize::try_from(id).ok())
            .and_then(|id| ordered.get_mut(id))
            .ok_or("INVALID_RPC_RESPONSE")?;
        if row["jsonrpc"] != "2.0" || slot.is_some() {
            return Err("INVALID_RPC_RESPONSE");
        }
        *slot = Some(
            if row.get("error").is_some() || row.get("result").is_none() {
                Err("RPC_READ_FAILED")
            } else {
                Ok(row["result"].take())
            },
        );
    }
    ordered
        .into_iter()
        .map(|item| item.ok_or("INVALID_RPC_RESPONSE"))
        .collect()
}
async fn stake_block(profile: &ModeratorProfile, tag: &str) -> Result<SourceBlock> {
    let rows = stake_batch(
        profile,
        &[
            ("eth_chainId", json!([])),
            ("eth_getBlockByNumber", json!([tag, false])),
        ],
    )
    .await?;
    if quantity(as_str(&rows[0])?)? != profile.deployment.chain_id {
        return Err("SOURCE_CHAIN_CHANGED");
    }
    source(&rows[1])
}
pub(crate) async fn read_moderator(
    profile: &ModeratorProfile,
    voter: &str,
) -> Result<ModeratorEvidence> {
    let (source, rows) = verified_head(profile, Some(voter), true).await?;
    let (moderator, funds) = decode_account(&rows)?;
    Ok(ModeratorEvidence {
        source,
        moderator,
        funds,
    })
}
async fn verified_head(
    profile: &ModeratorProfile,
    voter: Option<&str>,
    with_funds: bool,
) -> Result<(SourceBlock, Vec<Value>)> {
    let d = &profile.deployment;
    let block = stake_block(profile, "latest").await?;
    let pin = json!({"blockHash":block.hash,"requireCanonical":true});
    let mut calls = Vec::new();
    for contract in swarm_core::versioning::runtime_pins(d) {
        calls.push(("eth_getCode", json!([contract.address, pin])));
    }
    for link in swarm_core::link_checks(d) {
        calls.push((
            "eth_call",
            call_params(&link.contract_address, link.signature, "", &pin),
        ));
    }
    for sig in ["guidelinesVersion()", "guidelinesHash()"] {
        calls.push((
            "eth_call",
            call_params(&d.moderation.address, sig, "", &pin),
        ));
    }
    for word in swarm_core::versioning::word_checks(d).map_err(|e| e.0)? {
        calls.push((
            "eth_call",
            call_params(&word.contract, word.signature, &word.args, &pin),
        ));
    }
    let split = calls.len();
    if let Some(who) = voter {
        if with_funds {
            calls.extend(account_calls(profile, &pin, who)?.map(|args| ("eth_call", args)));
        } else {
            calls.push((
                "eth_call",
                call_params(
                    &d.stakes.address,
                    "infoOf(address)",
                    &address_word(who)?,
                    &pin,
                ),
            ));
        }
    }
    let mut rows = stake_batch(profile, &calls).await?;
    // The existing verifier still requires every exact method and argument.
    // If its requirements change, a missing response fails closed.
    crate::browser::versioning::verify_deployment(
        d,
        &pin,
        |method, params| {
            std::future::ready(
                calls[..split]
                    .iter()
                    .position(|(m, p)| *m == method && *p == params)
                    .map(|i| rows[i].clone())
                    .ok_or("INVALID_RPC_RESPONSE"),
            )
        },
        None,
        |error, _| error,
    )
    .await?;
    if with_funds && stake_block(profile, &format!("0x{:x}", block.number)).await? != block {
        return Err("SOURCE_BLOCK_CHANGED");
    }
    Ok((block, rows.split_off(split)))
}
fn decrement(mut n: Uint256) -> Result<Uint256> {
    for byte in n.0.iter_mut().rev() {
        let (v, carry) = byte.overflowing_sub(1);
        *byte = v;
        if !carry {
            return Ok(n);
        }
    }
    Err("CASE_CURSOR_UNDERFLOW")
}
// Presentation only. No queue result can authorize a wallet or disclosure.
#[derive(Clone)]
pub(crate) struct Participation {
    pub snapshot: CaseSnapshot,
    pub eligibility: Eligibility,
    pub reveal_schedule: Option<RevealSchedule>,
    pub challenge_bound: bool,
    pub uncertain: bool,
    pub next_widen: Option<u64>,
    pub topics: Vec<String>,
}
#[derive(Clone)]
pub(crate) struct Opportunity {
    pub public: PublicCase,
    pub personal: Option<Participation>,
}

// The queue reads only membership, never wallet balances or allowances.
// The same authenticated head can serve the recent, scheduled and older rows.
async fn queue_context(
    p: &ModeratorProfile,
    who: Option<&str>,
) -> Result<(Context, Option<StakeInfo>)> {
    let (block, rows) = verified_head(p, who, false).await?;
    let moderator = rows
        .first()
        .map(|raw| decode_stake(as_str(raw)?).map_err(|e| e.0))
        .transpose()?;
    Ok((
        Context {
            pin: json!({"blockHash":block.hash,"requireCanonical":true}),
            source: block,
            tag: "latest".into(),
        },
        moderator,
    ))
}

async fn queue_rows(
    p: &ModeratorProfile,
    ctx: &Context,
    account: Option<(&str, &StakeInfo)>,
    cases: &[(Uint256, CaseInfo)],
) -> Result<Vec<(Uint256, Result<Opportunity>)>> {
    let d = &p.deployment;
    let target = &d.moderation.address;
    let mut items = Vec::new();
    let floor = if account.is_some() && cases.iter().any(|(_, c)| needs_floor(c)) {
        read_floor(p, ctx).await
    } else {
        InitialCommitteeRule::Legacy
    };
    let bound = account.is_some()
        && cases.iter().any(|(_, c)| c.phase == 4)
        && view(p, ctx, target, "challengeIntentVersion()", "")
            .await
            .is_ok_and(|s| challenge_intent_supported(&s));
    for group in cases.chunks(4) {
        let mut calls = Vec::new();
        let mut ranges = Vec::new();
        for (id, case) in group {
            let start = calls.len();
            let args = id.abi();
            calls.push((
                "eth_call",
                call_params(target, "topicsOf(uint256)", &args, &ctx.pin),
            ));
            if let Some(f) = &d.persistent {
                let a = swarm_core::versioning::registration_args(target, *id).map_err(|e| e.0)?;
                calls.push((
                    "eth_call",
                    call_params(
                        &f.authority.address,
                        "registration(address,uint256)",
                        &a,
                        &ctx.pin,
                    ),
                ));
            }
            if let Some((who, _)) = account {
                let v = format!("{args}{}", address_word(who)?);
                calls.push((
                    "eth_call",
                    call_params(target, "voteOf(uint256,address)", &v, &ctx.pin),
                ));
            }
            if account.is_some() || (d.persistent.is_some() && needs_refund_evidence(case)) {
                for sig in ["pairScheduleOf(uint256)", "refundOwed(uint256)"] {
                    calls.push(("eth_call", call_params(target, sig, &args, &ctx.pin)));
                }
            }
            ranges.push(start..calls.len());
        }
        // Preserve slots even if a single RPC call failed. A malformed batch
        // envelope cannot establish identity and is rejected as a unit.
        let rows = match batch_items(p, &calls).await {
            Ok(rows) => rows,
            Err(code) => {
                items.extend(group.iter().map(|(id, _)| (*id, Err(code))));
                continue;
            }
        };
        for ((id, case), range) in group.iter().zip(ranges) {
            let parsed = (|| -> Result<Opportunity> {
                let raw = rows.get(range).ok_or("INVALID_RPC_RESPONSE")?;
                let mut slots = raw.iter();
                let mut take = || {
                    as_str(
                        slots
                            .next()
                            .ok_or("INVALID_RPC_RESPONSE")?
                            .as_ref()
                            .map_err(|e| *e)?,
                    )
                };
                let topics = topic_values(case, take()?)?;
                let registration = d.persistent.as_ref().map(|_| take()).transpose()?;
                let snapshot = if let Some((_, m)) = account {
                    Some(snapshot(
                        ctx,
                        *id,
                        case.clone(),
                        m.clone(),
                        floor,
                        [take()?, take()?, take()?],
                    )?)
                } else {
                    None
                };
                let target_moderation = if let Some(registration) = registration {
                    let schedule;
                    let refund = if let Some(s) = &snapshot {
                        refund_evidence(s)?
                    } else if needs_refund_evidence(case) {
                        schedule = decode_schedule(take()?).map_err(|e| e.0)?;
                        Some(RefundEvidence {
                            timestamp: ctx.source.timestamp,
                            schedule: &schedule,
                            owed: Uint256::hex(take()?).map_err(|e| e.0)?,
                        })
                    } else {
                        None
                    };
                    swarm_core::versioning::verify_registration_at(d, case, registration, refund)
                        .map_err(|e| e.0)?
                } else {
                    None
                };
                let public = PublicCase {
                    id: *id,
                    case: case.clone(),
                    topics,
                    source: ctx.source.clone(),
                    target_moderation,
                };
                let personal = if let Some(snapshot) = snapshot {
                    let uncertain =
                        !snapshot.initial_committee_floor.known() || case.phase == 4 && !bound;
                    Some(Participation {
                        topics: public.topics.clone(),
                        snapshot,
                        eligibility: Eligibility::NotOpen,
                        reveal_schedule: None,
                        challenge_bound: bound,
                        uncertain,
                        next_widen: None,
                    })
                } else {
                    None
                };
                Ok(Opportunity { public, personal })
            })();
            items.push((*id, parsed));
        }
    }
    // Batch optional reads separately so a missing seed or display capability
    // never hides another case, a recorded vote, or a deadline.
    if let Some((who, m)) = account {
        let mut calls = Vec::new();
        let mut positions = Vec::new();
        for (i, (id, row)) in items.iter().enumerate() {
            let Some(e) = row.as_ref().ok().and_then(|r| r.personal.as_ref()) else {
                continue;
            };
            if committee_at(&e.snapshot).is_none() {
                continue;
            }
            let unused = Uint256::hex(&e.snapshot.vote.commitment) == Ok(Uint256::ZERO);
            let args = if unused && m.staked && m.frozen_until <= ctx.source.timestamp {
                call_params(
                    target,
                    "isEligible(uint256,address)",
                    &format!("{}{}", id.abi(), address_word(who)?),
                    &ctx.pin,
                )
            } else if !unused && !verified_legacy(p) && e.snapshot.vote.revealed == 0 {
                call_params(target, "revealScheduleOf(uint256)", &id.abi(), &ctx.pin)
            } else {
                continue;
            };
            positions.push((i, unused));
            calls.push(("eth_call", args));
        }
        if !calls.is_empty() {
            let replies = batch_items(p, &calls).await.unwrap_or_default();
            for (slot, (i, unused)) in positions.into_iter().enumerate() {
                let Some(e) = items[i].1.as_mut().ok().and_then(|r| r.personal.as_mut()) else {
                    continue;
                };
                let raw = replies
                    .get(slot)
                    .and_then(|r| r.as_ref().ok())
                    .and_then(Value::as_str);
                if unused {
                    match raw.and_then(|v| decode_bool(v).ok()) {
                        Some(true) => e.eligibility = Eligibility::Selected,
                        Some(false) => e.eligibility = Eligibility::NotSelected,
                        None => e.uncertain = true,
                    }
                } else {
                    e.reveal_schedule =
                        raw.and_then(|v| decode_reveal_schedule(v, &e.snapshot).ok().flatten());
                }
            }
        }
    }
    // A verified widening time is only a scheduling hint. Re-read isEligible
    // at the boundary, without inferring eligibility from the clock.
    let later = items
        .iter()
        .enumerate()
        .filter_map(|(i, (id, row))| {
            let e = row.as_ref().ok()?.personal.as_ref()?;
            if e.eligibility != Eligibility::NotSelected || verified_legacy(p) {
                return None;
            }
            let committee = committee_at(&e.snapshot)?;
            let args = format!("{}{}", id.abi(), Uint256::from_u64(committee.into()).abi());
            Some((
                i,
                committee,
                (
                    "eth_call",
                    call_params(
                        target,
                        "eligibilityScheduleOf(uint256,uint8)",
                        &args,
                        &ctx.pin,
                    ),
                ),
            ))
        })
        .collect::<Vec<_>>();
    if !later.is_empty() {
        let calls = later
            .iter()
            .map(|(_, _, call)| call.clone())
            .collect::<Vec<_>>();
        if let Ok(values) = batch_items(p, &calls).await {
            for ((i, committee, _), raw) in later.into_iter().zip(values) {
                if let Some(e) = items[i].1.as_mut().ok().and_then(|r| r.personal.as_mut()) {
                    e.next_widen = raw
                        .ok()
                        .and_then(|v| {
                            decode_eligibility_schedule(v.as_str()?, &e.snapshot, committee).ok()
                        })
                        .map(|s| s.next_widen_at)
                        .filter(|t| *t != 0);
                }
            }
        }
    }
    if stake_block(p, &format!("0x{:x}", ctx.source.number)).await? != ctx.source {
        return Err("SOURCE_BLOCK_CHANGED");
    }
    Ok(items)
}

async fn collect_rows(
    profile: &ModeratorProfile,
    ctx: &Context,
    account: Option<(&str, &StakeInfo)>,
    ids: &[Uint256],
    include_closed: bool,
) -> Result<CasePage> {
    if ids.len() > 24 || ids.contains(&Uint256::ZERO) {
        return Err("INVALID_CASE_PAGE");
    }
    let mut candidates = Vec::new();
    let mut failed = BTreeSet::new();
    if !ids.is_empty() {
        let calls = ids
            .iter()
            .map(|id| {
                (
                    "eth_call",
                    call_params(
                        &profile.deployment.moderation.address,
                        "caseInfo(uint256)",
                        &id.abi(),
                        &ctx.pin,
                    ),
                )
            })
            .collect::<Vec<_>>();
        for (&id, result) in ids.iter().zip(batch_items(profile, &calls).await?) {
            match result.and_then(|v| decode_case(as_str(&v)?).map_err(|e| e.0)) {
                Ok(c)
                    if include_closed
                        || (matches!(c.phase, 1 | 2 | 4)
                            || account.is_some() && c.phase == 3 && c.outcome_seed_block == 0)
                            && c.phase_deadline > ctx.source.timestamp =>
                {
                    candidates.push((id, c))
                }
                Ok(_) => {}
                Err(_) => {
                    failed.insert(id);
                }
            }
        }
    }
    let mut cases = Vec::new();
    for (id, r) in queue_rows(profile, ctx, account, &candidates).await? {
        match r {
            Ok(r)
                if include_closed
                    || r.public.case.phase != 3
                    || r.personal.as_ref().is_some_and(|e| {
                        case_actions(&e.snapshot, e.eligibility).allowed(Action::Reveal)
                    }) =>
            {
                cases.push(r)
            }
            Ok(_) => {}
            Err(_) => {
                failed.insert(id);
            }
        }
    }
    Ok(CasePage {
        cases,
        failed,
        checked: ids.to_vec(),
        next_cursor: None,
    })
}
pub(crate) async fn work_page(
    p: &ModeratorProfile,
    who: &str,
    ids: &[Uint256],
) -> Result<CasePage> {
    let (ctx, m) = queue_context(p, Some(who)).await?;
    collect_rows(p, &ctx, m.as_ref().map(|v| (who, v)), ids, true).await
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Arrivals {
    pub through: Uint256,
    pub newest: Uint256,
}

const DISCOVERY_LIMIT: usize = 24;
pub(crate) const WATCH_LIMIT: usize = DISCOVERY_LIMIT - 3;

// Manual pages remain chronological. Automatic reads cover a continuous
// gap, even if newer cases keep arriving during the older-case scan.
pub(crate) fn discovery_batch(
    newest: Uint256,
    cursor: Option<Uint256>,
    due: &[Uint256],
    manual: bool,
    arrivals: Arrivals,
) -> Result<(Vec<Uint256>, Option<Uint256>, Arrivals)> {
    let mut ids = Vec::with_capacity(DISCOVERY_LIMIT);
    let mut through = newest;
    if !manual {
        through = arrivals.through.min(newest);
        // Reserve three history reads. The first ten scheduled reads are
        // protected under load. Each side can use the other's idle slots.
        let mut watch = due
            .iter()
            .copied()
            .filter(|id| *id <= newest && *id != Uint256::ZERO);
        ids.extend(watch.by_ref().take(10));
        while through < newest && ids.len() < WATCH_LIMIT - 1 {
            through = swarm_core::search::increment(through).map_err(|e| e.0)?;
            if !ids.contains(&through) {
                ids.push(through);
            }
        }
        if !ids.contains(&newest) && newest != Uint256::ZERO && newest > through {
            ids.push(newest);
            if swarm_core::search::increment(through).map_err(|e| e.0)? == newest {
                through = newest;
            }
        }
        for id in watch {
            if ids.len() == WATCH_LIMIT {
                break;
            }
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
    }
    let mut id = cursor.unwrap_or(through).min(through);
    while id != Uint256::ZERO && ids.len() < DISCOVERY_LIMIT {
        if !ids.contains(&id) {
            ids.push(id);
        }
        id = decrement(id)?;
    }
    Ok((
        ids,
        (id != Uint256::ZERO).then_some(id),
        Arrivals { through, newest },
    ))
}

pub(crate) async fn list_cases(
    profile: &ModeratorProfile,
    voter: Option<&str>,
    cursor: Option<Uint256>,
    due: &[Uint256],
    include_closed: bool,
    manual: bool,
    arrivals: Arrivals,
) -> Result<(CasePage, Arrivals)> {
    let (ctx, m) = queue_context(profile, voter).await?;
    let next = Uint256::hex(
        &view(
            profile,
            &ctx,
            &profile.deployment.moderation.address,
            "nextCaseId()",
            "",
        )
        .await?,
    )
    .map_err(|e| e.0)?;
    let newest = decrement(next)?;
    let (ids, next_cursor, progress) = discovery_batch(newest, cursor, due, manual, arrivals)?;
    let mut page = collect_rows(profile, &ctx, voter.zip(m.as_ref()), &ids, include_closed).await?;
    page.next_cursor = next_cursor;
    Ok((page, progress))
}

async fn public_case_at(
    profile: &ModeratorProfile,
    ctx: &Context,
    id: Uint256,
) -> Result<PublicCase> {
    if id == Uint256::ZERO {
        return Err("INVALID_CASE_ID");
    }
    let target = &profile.deployment.moderation.address;
    let case = decode_case(&view(profile, ctx, target, "caseInfo(uint256)", &id.abi()).await?)
        .map_err(|e| e.0)?;
    let schedule;
    let refund = if profile.deployment.persistent.is_some() && needs_refund_evidence(&case) {
        schedule = decode_schedule(
            &view(profile, ctx, target, "pairScheduleOf(uint256)", &id.abi()).await?,
        )
        .map_err(|e| e.0)?;
        Some(RefundEvidence {
            timestamp: ctx.source.timestamp,
            schedule: &schedule,
            owed: Uint256::hex(
                &view(profile, ctx, target, "refundOwed(uint256)", &id.abi()).await?,
            )
            .map_err(|e| e.0)?,
        })
    } else {
        None
    };
    let target_moderation =
        crate::browser::versioning::case(profile, &ctx.pin, id, &case, refund).await?;
    let topics = topic_values(
        &case,
        &view(profile, ctx, target, "topicsOf(uint256)", &id.abi()).await?,
    )?;
    Ok(PublicCase {
        id,
        topics,
        case,
        source: ctx.source.clone(),
        target_moderation,
    })
}
pub(crate) async fn read_public_case(
    profile: &ModeratorProfile,
    id: Uint256,
) -> Result<PublicCase> {
    let ctx = begin(profile, "latest").await?;
    if id == Uint256::ZERO {
        return Err("INVALID_CASE_ID");
    }
    let raw_next = view(
        profile,
        &ctx,
        &profile.deployment.moderation.address,
        "nextCaseId()",
        "",
    )
    .await?;
    if raw_next.len() != 66 {
        return Err("INVALID_ABI_RESULT");
    }
    let next = Uint256::hex(&raw_next).map_err(|e| e.0)?;
    if next == Uint256::ZERO {
        return Err("INVALID_ABI_RESULT");
    }
    if id >= next {
        finish(profile, &ctx).await?;
        return Err("VERIFIED_CASE_NOT_FOUND");
    }
    let case = public_case_at(profile, &ctx, id).await?;
    finish(profile, &ctx).await?;
    Ok(case)
}
/// Construct a link only. The UI must open it separately with noopener/noreferrer;
/// downloaded content is never inserted into the application's DOM.
pub(crate) fn content_url(profile: &ModeratorProfile, hash: &str) -> Result<String> {
    let origin = crate::browser::application_origin()?;
    swarm_core::review::separate_content_url(
        &profile.gateway_url,
        &profile.content_path,
        hash,
        &origin,
    )
    .map_err(|e| e.0)
}
#[cfg(feature = "isolated-moderator")]
thread_local! {
    pub(super) static ISOLATED_GUIDELINES: std::cell::OnceCell<Vec<u8>> = const { std::cell::OnceCell::new() };
}
pub(crate) async fn guidelines(profile: &ModeratorProfile) -> Result<String> {
    let init = RequestInit::new();
    init.set_method("GET");

    #[cfg(not(feature = "isolated-moderator"))]
    let bytes = fetch(&profile.guidelines_url, &init, MAX_REVIEW_BYTES).await?;
    #[cfg(feature = "isolated-moderator")]
    let bytes = ISOLATED_GUIDELINES
        .with(|g| g.get().cloned())
        .ok_or("RESOURCE_READ_FAILED")?;
    verify_guideline_bytes(&bytes, &profile.deployment.guidelines.hash).map_err(|e| e.0)
}
pub(crate) async fn load_review<F, S>(
    profile: &ModeratorProfile,
    meta_hash: &str,
    topics: &[String],
    guideline_result: Result<String>,
    is_current: F,
    on_status: S,
) -> Result<VerifiedReview>
where
    F: Fn() -> bool + 'static,
    S: Fn(String) + 'static,
{
    let metadata_result = async {
        let bytes = crate::browser::transport::read_swarm_resource(
            profile, meta_hash, is_current, on_status,
        )
        .await?;
        parse_metadata(&bytes, meta_hash, topics).map_err(|e| e.0)
    }
    .await;
    // Preserve the existing review policy: invalid metadata blocks approving a
    // listing, but does not prevent a moderator from reviewing and rejecting it.
    let (metadata, metadata_error) = match metadata_result {
        Ok(v) => (Some(v), None),
        Err("CANCELLED") => return Err("CANCELLED"),
        Err(e) => (None, Some(e)),
    };
    let (guidelines_text, guidelines_error) = match guideline_result {
        Ok(v) => (Some(v), None),
        Err(e) => (None, Some(e)),
    };
    Ok(VerifiedReview {
        metadata,
        metadata_error,
        guidelines_text,
        guidelines_error,
    })
}
