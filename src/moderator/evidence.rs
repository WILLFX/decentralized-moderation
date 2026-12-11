//! Canonical-block-pinned moderator evidence and authenticated review documents.
use crate::browser::{
    transport::{as_str, fetch, parse_block as source, quantity, rpc},
    BrowserResult as Result,
};
use serde_json::{json, Value};
use swarm_core::moderator::*;
use swarm_core::review::{parse_metadata, verify_guideline_bytes, Metadata, MAX_REVIEW_BYTES};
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
pub(crate) struct CasePage {
    pub source: SourceBlock,
    pub cases: Vec<CaseEvidence>,
    pub next_cursor: Option<Uint256>,
    pub scanned: u8,
}
pub(crate) struct VerifiedReview {
    pub metadata: Option<Metadata>,
    pub metadata_error: Option<&'static str>,
    pub guidelines_text: Option<String>,
    pub guidelines_error: Option<&'static str>,
}
struct Context {
    source: SourceBlock,
    raw_source: Value,
    tag: String,
    pin: Value,
    purpose: ReadPurpose,
}

#[derive(Clone, Copy, PartialEq)]
enum ReadPurpose {
    Evidence,
    DeploymentVerification,
}

impl ReadPurpose {
    fn error(self, evidence: &'static str, verification: &'static str) -> &'static str {
        match self {
            Self::Evidence => evidence,
            Self::DeploymentVerification => verification,
        }
    }
}

pub(crate) async fn verify_deployment(profile: &ModeratorProfile) -> Result<SourceBlock> {
    let ctx = begin_for(profile, "latest", ReadPurpose::DeploymentVerification).await?;
    finish(profile, &ctx).await?;
    Ok(ctx.source)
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
    begin_for(profile, tag, ReadPurpose::Evidence).await
}
async fn begin_for(profile: &ModeratorProfile, tag: &str, purpose: ReadPurpose) -> Result<Context> {
    let ctx = select_context(profile, tag, purpose).await?;
    verify_context(profile, &ctx).await?;
    Ok(ctx)
}
async fn select_context(
    profile: &ModeratorProfile,
    tag: &str,
    purpose: ReadPurpose,
) -> Result<Context> {
    if !["latest", "finalized"].contains(&tag) {
        return Err("INVALID_BLOCK_TAG");
    }
    chain(profile).await.map_err(|error| {
        if error == "SOURCE_CHAIN_CHANGED" {
            purpose.error(error, "DEPLOYMENT_CHAIN_MISMATCH")
        } else {
            error
        }
    })?;
    let raw_source = rpc(profile, "eth_getBlockByNumber", json!([tag, false])).await?;
    if purpose == ReadPurpose::DeploymentVerification {
        // Preserve setup's validation order and original RPC spelling.
        quantity(as_str(&raw_source["number"])?)?;
        quantity(as_str(&raw_source["timestamp"])?)?;
    }
    let block = source(&raw_source)?;
    let hash = match purpose {
        ReadPurpose::Evidence => block.hash.as_str(),
        ReadPurpose::DeploymentVerification => as_str(&raw_source["hash"])?,
    };
    let ctx = Context {
        pin: json!({"blockHash":hash,"requireCanonical":true}),
        source: block,
        raw_source,
        tag: tag.into(),
        purpose,
    };
    Ok(ctx)
}
async fn verify_context(profile: &ModeratorProfile, ctx: &Context) -> Result<()> {
    crate::browser::versioning::verify_deployment(
        &profile.deployment,
        &ctx.pin,
        |method, args| rpc(profile, method, args),
        None,
        |error, setup_error| ctx.purpose.error(error, setup_error),
    )
    .await
}
async fn finish(profile: &ModeratorProfile, ctx: &Context) -> Result<()> {
    let number = match ctx.purpose {
        ReadPurpose::Evidence => json!(format!("0x{:x}", ctx.source.number)),
        ReadPurpose::DeploymentVerification => ctx.raw_source["number"].clone(),
    };
    let canonical = rpc(profile, "eth_getBlockByNumber", json!([number, false])).await?;
    let changed = match ctx.purpose {
        ReadPurpose::Evidence => source(&canonical)? != ctx.source,
        ReadPurpose::DeploymentVerification => ["number", "hash", "timestamp"]
            .iter()
            .any(|field| canonical[field] != ctx.raw_source[field]),
    };
    if changed {
        return Err(ctx.purpose.error(
            "SOURCE_BLOCK_CHANGED",
            "SOURCE_BLOCK_CHANGED: refresh the evidence.",
        ));
    }
    if ctx.tag == "finalized"
        && source(&rpc(profile, "eth_getBlockByNumber", json!(["finalized", false])).await?)?
            != ctx.source
    {
        return Err("FINALIZED_TAG_CHANGED");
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
async fn moderator_at(
    profile: &ModeratorProfile,
    ctx: &Context,
    voter: &str,
) -> Result<(StakeInfo, ModeratorFunds)> {
    let addr = address_word(voter)?;
    let d = &profile.deployment;
    let allowance_args = format!("{addr}{}", address_word(&d.stakes.address)?);
    let mut reads = futures_util::future::join_all([
        view(profile, ctx, &d.stakes.address, "infoOf(address)", &addr),
        view(profile, ctx, &d.stakes.address, "stakeAmount()", ""),
        view(profile, ctx, &d.token.address, "balanceOf(address)", &addr),
        view(
            profile,
            ctx,
            &d.token.address,
            "allowance(address,address)",
            &allowance_args,
        ),
    ])
    .await
    .into_iter();
    // Validate in the original order; all reads use the same canonical block pin.
    let moderator = decode_stake(&reads.next().unwrap()?).map_err(|e| e.0)?;
    let stake_amount = Uint256::hex(&reads.next().unwrap()?).map_err(|e| e.0)?;
    let balance = Uint256::hex(&reads.next().unwrap()?).map_err(|e| e.0)?;
    let allowance = Uint256::hex(&reads.next().unwrap()?).map_err(|e| e.0)?;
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
    let target_moderation = crate::browser::versioning::case(profile, &ctx.pin, id, &case).await?;
    let vote = decode_vote(&reads.next().unwrap()?).map_err(|e| e.0)?;
    let schedule = decode_schedule(&reads.next().unwrap()?).map_err(|e| e.0)?;
    let all_topics = decode_topics(&reads.next().unwrap()?).map_err(|e| e.0)?;
    if !(1..=5).contains(&case.topic_count) {
        return Err("INVALID_CASE_TOPICS");
    }
    let topics = all_topics[..case.topic_count as usize].to_vec();
    let refund_owed = Uint256::hex(&reads.next().unwrap()?).map_err(|e| e.0)?;
    // Never add a capability/history read to the successful reveal path.
    let outcome_recovery = if case.outcome_seed_block != 0 && [3, 5, 6].contains(&case.phase) {
        view(profile, ctx, target, "outcomeRecoveryOf(uint256)", &args)
            .await
            .ok()
            .and_then(|raw| decode_outcome_recovery(&raw, &case).ok())
    } else {
        None
    };
    let initial_committee_floor =
        if case.challenges == 0 && [1, 2].contains(&case.phase) && !verified_legacy(profile) {
            view(profile, ctx, target, "initialCommitteeRevealFloor()", "")
                .await
                .ok()
                .filter(|raw| raw.len() == 66)
                .and_then(|raw| Uint256::hex(&raw).ok())
                .filter(|floor| *floor != Uint256::ZERO)
                .map(InitialCommitteeRule::Minimum)
                .unwrap_or(InitialCommitteeRule::Unknown)
        } else {
            InitialCommitteeRule::Legacy
        };
    let snapshot = CaseSnapshot {
        initial_committee_floor,
        outcome_recovery,
        case_id: id,
        source: ctx.source.clone(),
        case,
        vote,
        schedule,
        moderator,
        refund_owed,
    };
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
    let ctx = select_context(profile, "latest", ReadPurpose::Evidence).await?;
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
    let ctx = select_context(profile, tag, ReadPurpose::Evidence).await?;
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
        raw_source: json!({"number":format!("0x{:x}",block.number),"hash":block.hash,"timestamp":format!("0x{:x}",block.timestamp)}),
        pin: json!({"blockHash":block.hash,"requireCanonical":true}),
        tag: "latest".into(),
        purpose: ReadPurpose::Evidence,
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
    let finalized = select_context(profile, "finalized", ReadPurpose::Evidence).await?;
    let latest = select_context(profile, "latest", ReadPurpose::Evidence).await?;
    let (finalized, latest) = futures_util::future::join(
        read_case_at(profile, voter, id, &finalized),
        read_case_at(profile, voter, id, &latest),
    )
    .await;
    Ok((finalized?, latest?))
}
pub(crate) async fn read_moderator(
    profile: &ModeratorProfile,
    voter: &str,
) -> Result<ModeratorEvidence> {
    address_word(voter)?;
    let ctx = begin(profile, "latest").await?;
    let (moderator, funds) = moderator_at(profile, &ctx, voter).await?;
    finish(profile, &ctx).await?;
    Ok(ModeratorEvidence {
        source: ctx.source,
        moderator,
        funds,
    })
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
pub(crate) async fn list_cases(
    profile: &ModeratorProfile,
    voter: &str,
    cursor: Option<Uint256>,
    limit: u8,
    include_closed: bool,
) -> Result<CasePage> {
    if cursor == Some(Uint256::ZERO) || !(1..=10).contains(&limit) {
        return Err("INVALID_CASE_PAGE");
    }
    address_word(voter)?;
    let ctx = begin(profile, "latest").await?;
    let (m, f) = moderator_at(profile, &ctx, voter).await?;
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
    let mut id = cursor.unwrap_or(newest);
    if id > newest {
        return Err("INVALID_CASE_PAGE");
    }
    let mut cases = Vec::new();
    let mut scanned = 0;
    while id != Uint256::ZERO && scanned < 30 && cases.len() < limit as usize {
        scanned += 1;
        // Skip non-commit phases cheaply; deadline and capability decisions still
        // use complete pinned evidence before a card is treated as open.
        let candidate = if include_closed {
            true
        } else {
            let c = decode_case(
                &view(
                    profile,
                    &ctx,
                    &profile.deployment.moderation.address,
                    "caseInfo(uint256)",
                    &id.abi(),
                )
                .await?,
            )
            .map_err(|e| e.0)?;
            [1, 2].contains(&c.phase)
        };
        if candidate {
            let e = case_at(profile, &ctx, voter, id, m.clone(), f.clone()).await?;
            if include_closed || committee_at(&e.snapshot).is_some() {
                cases.push(e);
            }
        }
        id = decrement(id)?;
    }
    // Stable partition: open cases first, newest first within each group.
    cases.sort_by_key(|e| committee_at(&e.snapshot).is_none());
    finish(profile, &ctx).await?;
    Ok(CasePage {
        source: ctx.source,
        cases,
        next_cursor: if id != Uint256::ZERO { Some(id) } else { None },
        scanned,
    })
}
/// Construct a link only. The UI must open it separately with noopener/noreferrer;
/// downloaded content is never inserted into the application's DOM.
pub(crate) fn content_url(profile: &ModeratorProfile, hash: &str) -> Result<String> {
    let origin = web_sys::window()
        .ok_or("BROWSER_REQUIRED")?
        .location()
        .origin()
        .map_err(|_| "BROWSER_REQUIRED")?;
    swarm_core::review::separate_content_url(
        &profile.gateway_url,
        &profile.content_path,
        hash,
        &origin,
    )
    .map_err(|e| e.0)
}
fn resource_url(profile: &ModeratorProfile, path: &str, hash: &str) -> Result<String> {
    swarm_core::review::resource_url(&profile.gateway_url, path, hash).map_err(|e| e.0)
}
pub(crate) async fn load_review(
    profile: &ModeratorProfile,
    meta_hash: &str,
    topics: &[String],
) -> Result<VerifiedReview> {
    let init = RequestInit::new();
    init.set_method("GET");
    let guideline_result = async {
        let bytes = fetch(&profile.guidelines_url, &init, MAX_REVIEW_BYTES).await?;
        verify_guideline_bytes(&bytes, &profile.deployment.guidelines.hash).map_err(|e| e.0)
    }
    .await;
    let metadata_result = async {
        let bytes = fetch(
            &resource_url(profile, &profile.metadata_path, meta_hash)?,
            &init,
            MAX_REVIEW_BYTES,
        )
        .await?;
        parse_metadata(&bytes, meta_hash, topics).map_err(|e| e.0)
    }
    .await;
    // Preserve the existing review policy: invalid metadata blocks approving a
    // listing, but does not prevent a moderator from reviewing and rejecting it.
    let (metadata, metadata_error) = match metadata_result {
        Ok(v) => (Some(v), None),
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
