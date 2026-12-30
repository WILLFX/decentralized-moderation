//! Transaction coordination. Every entry is an explicit UI operation. Public
//! transaction history omits calldata, vote choices, salts and recovery data.
use super::{
    evidence::{self, CaseEvidence},
    vault::{random_bytes, VoteVault},
};
use crate::browser::{transport::rpc, wallet, BrowserResult as Result};
use js_sys::Date;
use serde_json::{json, Value};
use std::rc::Rc;
use swarm_core::{moderator::*, recovery::VoteRecord, ModeratorProfile};

pub(crate) struct Session {
    pub profile: ModeratorProfile,
    pub voter: String,
    pub vault: VoteVault,
    pub active: Rc<dyn Fn() -> bool>,
    pub request_boundary: Option<(u64, u64)>,
}
pub(crate) struct Broadcast {
    pub hash: String,
    pub warning: Option<&'static str>,
}
impl Session {
    pub fn current(&self) -> Result<()> {
        if (self.active)() {
            Ok(())
        } else {
            Err("CONTEXT_CHANGED")
        }
    }
    pub async fn read(&self, id: Uint256, tag: &str) -> Result<CaseEvidence> {
        self.current()?;
        let e = evidence::read_case(&self.profile, &self.voter, id, tag).await?;
        self.current()?;
        Ok(e)
    }
    async fn read_reveal_pair(&self, id: Uint256) -> Result<(CaseEvidence, CaseEvidence)> {
        self.current()?;
        let pair = evidence::read_reveal_pair(&self.profile, &self.voter, id).await?;
        self.current()?;
        Ok(pair)
    }
    fn record(&self, v: &VoteRecord) -> Result<Uint256> {
        let value = v.clone().normalized().map_err(|e| e.0)?;
        if value.chain_id != self.profile.deployment.chain_id.to_string()
            || !value
                .contract
                .eq_ignore_ascii_case(&self.profile.deployment.moderation.address)
            || !value.voter.eq_ignore_ascii_case(&self.voter)
        {
            return Err("CONTEXT_CHANGED");
        }
        let id = Uint256::decimal(&value.case_id).map_err(|e| e.0)?;
        let computed = make_commitment(
            self.profile.deployment.chain_id,
            &value.contract,
            id,
            value.round,
            &value.voter,
            value.vote,
            &value.salt,
        )
        .map_err(|e| e.0)?;
        if computed != value.commitment {
            return Err("SECRET_MISMATCH");
        }
        Ok(id)
    }
    fn stored(&self, v: &VoteRecord, backup: bool) -> Result<()> {
        self.current()?;
        self.record(v)?;
        if if backup {
            self.vault.get_vote(&v.context())?.as_ref() != Some(v)
        } else {
            !self.vault.list_votes()?.contains(v)
        } {
            return Err("SECRET_MISMATCH");
        }
        if backup && !self.vault.is_backed_up(&v.context())? {
            return Err("BACKUP_REQUIRED");
        }
        Ok(())
    }
    pub async fn draft(&self, id: Uint256, vote: u8) -> Result<VoteRecord> {
        self.save_choice(id, vote, None).await
    }
    pub async fn change_choice(&self, original: &VoteRecord, vote: u8) -> Result<VoteRecord> {
        let id = self.record(original)?;
        self.save_choice(id, vote, Some(original)).await
    }
    async fn save_choice(
        &self,
        id: Uint256,
        vote: u8,
        original: Option<&VoteRecord>,
    ) -> Result<VoteRecord> {
        crate::moderator::requests::ensure_clear(&self.profile, &self.voter)?;
        if !self.vault.is_unlocked() {
            return Err("VAULT_LOCKED");
        }
        if ![1, 2].contains(&vote) {
            return Err("INVALID_VOTE");
        }
        let e = self.read(id, "latest").await?;
        let actions = case_actions(&e.snapshot, e.eligibility);
        if !actions.allowed(Action::Commit) {
            return Err("ACTION_UNAVAILABLE");
        }
        let committee = actions.committee.ok_or("COMMIT_WINDOW_CLOSED")?;
        let context = swarm_core::recovery::VoteContext {
            chain_id: self.profile.deployment.chain_id.to_string(),
            contract: self
                .profile
                .deployment
                .moderation
                .address
                .to_ascii_lowercase(),
            voter: self.voter.clone(),
            case_id: id.to_decimal(),
            round: e.snapshot.case.challenges,
            committee,
        };
        if let Some(original) = original {
            if original.context() != context || !self.vault.can_correct(original) {
                return Err("CHOICE_PROTECTED");
            }
        } else if let Some(v) = self.vault.get_vote(&context)? {
            self.record(&v)?;
            if v.vote != vote {
                return Err("VOTE_CONFLICT");
            }
            return Ok(v);
        }
        let mut bytes = random_bytes(32)?;
        let salt = format!("0x{}", hex::encode(&bytes));
        bytes.fill(0);
        let commitment = make_commitment(
            self.profile.deployment.chain_id,
            &context.contract,
            id,
            context.round,
            &self.voter,
            vote,
            &salt,
        )
        .map_err(|e| e.0)?;
        let v = VoteRecord {
            chain_id: context.chain_id,
            contract: context.contract,
            voter: context.voter,
            case_id: context.case_id,
            round: context.round,
            committee,
            commitment,
            vote,
            salt,
        };
        self.current()?;
        crate::moderator::requests::ensure_clear(&self.profile, &self.voter)?;
        let saved = if let Some(original) = original {
            self.vault.correct_vote(original, v).await?
        } else {
            self.vault.save_vote(v).await?
        };
        self.current()?;
        Ok(saved)
    }
    pub fn saved_for(&self, e: &CaseEvidence) -> Result<VoteRecord> {
        self.current()?;
        let s = &e.snapshot;
        let context = swarm_core::recovery::VoteContext {
            chain_id: self.profile.deployment.chain_id.to_string(),
            contract: self.profile.deployment.moderation.address.clone(),
            voter: self.voter.clone(),
            case_id: s.case_id.to_decimal(),
            round: s.case.challenges,
            committee: s.vote.committee,
        };
        let record = crate::moderator::saved_vote::matching_record(
            &context,
            &s.vote.commitment,
            &self.vault.list_votes()?,
        )?;
        self.record(&record)?;
        Ok(record)
    }
    async fn reveal_ready(&self, v: &VoteRecord) -> Result<CaseEvidence> {
        let id = self.record(v)?;
        let clock = web_sys::window()
            .ok_or("CLOCK_INVALID")?
            .performance()
            .ok_or("CLOCK_INVALID")?;
        let start = clock.now();
        let (finalized, latest) = self.read_reveal_pair(id).await?;
        let end = clock.now();
        let wall = Date::now();
        if !start.is_finite()
            || !end.is_finite()
            || end < start
            || !wall.is_finite()
            || wall < 0.0
            || wall > 9_007_199_254_740_991.0
            || end - start > 9_007_199_254_740_991.0
        {
            return Err("CLOCK_INVALID");
        }
        let input = GuardInput {
            case_id: id,
            voter: &self.voter,
            commitment: &v.commitment,
            expected_round: v.round,
        };
        let guard = check_reveal(
            &finalized.snapshot,
            &latest.snapshot,
            &input,
            &self.profile.timing,
            wall.floor() as u64,
            (end - start).ceil() as u64,
        );
        if !guard.ready {
            return Err(guard.reason);
        }
        self.current()?;
        Ok(latest)
    }
    /// Read-only presentation check using the public commitment. It does not
    /// load a secret, reserve a request, or replace either send-time guard.
    pub async fn reveal_status(&self, id: Uint256) -> Result<(CaseEvidence, Option<&'static str>)> {
        let clock = web_sys::window()
            .ok_or("CLOCK_INVALID")?
            .performance()
            .ok_or("CLOCK_INVALID")?;
        let start = clock.now();
        let (finalized, latest) = self.read_reveal_pair(id).await?;
        let end = clock.now();
        let wall = Date::now();
        if !start.is_finite()
            || !end.is_finite()
            || end < start
            || !wall.is_finite()
            || wall < 0.0
            || wall > 9_007_199_254_740_991.0
            || end - start > 9_007_199_254_740_991.0
        {
            return Err("CLOCK_INVALID");
        }
        let decision = check_reveal(
            &finalized.snapshot,
            &latest.snapshot,
            &GuardInput {
                case_id: id,
                voter: &self.voter,
                commitment: &latest.snapshot.vote.commitment,
                expected_round: latest.snapshot.vote.round,
            },
            &self.profile.timing,
            wall.floor() as u64,
            (end - start).ceil() as u64,
        );
        self.current()?;
        Ok((
            latest,
            if decision.ready {
                None
            } else {
                Some(decision.reason)
            },
        ))
    }
    pub async fn commit(&self, v: &VoteRecord, waiting_for_wallet: impl Fn()) -> Result<Broadcast> {
        self.stored(v, true)?;
        // Consume before any attempt. Rejection or absent chain state cannot restore it.
        self.vault.seal_choice(v);
        let id = self.record(v)?;
        self.current()?;
        let (e, commit_bound) = evidence::read_commit_case(&self.profile, &self.voter, id).await?;
        self.current()?;
        let input = ActionInput {
            action: Action::Commit,
            case_id: id,
            voter: &self.voter,
            beneficiary: None,
            expected_round: Some(v.round),
            commit_bound,
            expected_committee: Some(v.committee),
            expected_outcome: None,
            commitment: Some(&v.commitment),
            vote: None,
            salt: None,
        };
        let data = prepare_action(
            self.profile.deployment.chain_id,
            &self.profile.deployment.moderation.address,
            &e.snapshot,
            e.eligibility,
            &input,
        )
        .map_err(|e| e.0)?;
        wallet::check(self.profile.deployment.chain_id, &self.voter).await?;
        self.stored(v, true)?;
        let request = self
            .reserve(
                &self.profile.deployment.moderation.address,
                &data,
                "commit",
                Some(id),
            )
            .await?;
        waiting_for_wallet();
        self.broadcast_reserved(
            &self.profile.deployment.moderation.address,
            &data,
            "commit",
            Some(id),
            request,
            #[cfg(feature = "isolated-moderator")]
            0.0,
        )
        .await
    }
    pub async fn reveal(&self, id: Uint256) -> Result<Broadcast> {
        let e = self.read(id, "latest").await?;
        let v = self.saved_for(&e)?;
        self.stored(&v, false)?;
        self.vault.seal_choice(&v);
        // Strong guard first, then intent preparation, then a SECOND guard after
        // wallet reads and immediately before disclosing calldata to the wallet.
        let current = self.reveal_ready(&v).await?;
        let input = ActionInput {
            action: Action::Reveal,
            case_id: id,
            voter: &self.voter,
            beneficiary: None,
            expected_round: Some(v.round),
            commit_bound: false,
            expected_committee: None,
            expected_outcome: None,
            commitment: None,
            vote: Some(v.vote),
            salt: Some(&v.salt),
        };
        let data = prepare_action(
            self.profile.deployment.chain_id,
            &self.profile.deployment.moderation.address,
            &current.snapshot,
            current.eligibility,
            &input,
        )
        .map_err(|e| e.0)?;
        wallet::check(self.profile.deployment.chain_id, &self.voter).await?;
        self.stored(&v, false)?;
        // Complete durable IO BEFORE the final guard. Even synchronous storage
        // can stall long enough to consume the disclosure budget.
        let request = self
            .reserve(
                &self.profile.deployment.moderation.address,
                &data,
                "reveal",
                Some(id),
            )
            .await?;
        #[cfg(feature = "isolated-moderator")]
        let started = Date::now();
        let checked = self
            .reveal_ready(&v)
            .await
            .and_then(|latest| self.stored(&v, false).map(|_| latest));
        let _latest = match checked {
            Ok(latest) => latest,
            Err(error) => {
                crate::moderator::requests::not_sent(&self.profile, &self.voter, request).await?;
                return Err(error);
            }
        };
        // Bound delivery to the remaining evidence and inclusion budgets. A
        // delayed MessagePort task must never start a late wallet prompt.
        #[cfg(feature = "isolated-moderator")]
        let until = {
            let t = &self.profile.timing;
            let head = _latest.snapshot.source.timestamp;
            let deadline = _latest.snapshot.case.phase_deadline;
            let latest_second = deadline
                .saturating_sub(t.inclusion_budget_seconds)
                .min(
                    head.saturating_add(t.max_head_lag_seconds)
                        .saturating_add(1),
                )
                .saturating_sub(t.clock_error_seconds);
            (latest_second as f64 * 1000.0)
                .min(started + t.max_evidence_age_seconds as f64 * 1000.0)
        };
        self.broadcast_reserved(
            &self.profile.deployment.moderation.address,
            &data,
            "reveal",
            Some(id),
            request,
            #[cfg(feature = "isolated-moderator")]
            until,
        )
        .await
    }

    pub async fn action(
        &self,
        id: Uint256,
        action: Action,
        round: u8,
        outcome: u8,
        waiting_for_wallet: impl Fn(),
    ) -> Result<Broadcast> {
        if [Action::Commit, Action::Reveal].contains(&action) {
            return Err("EXPLICIT_VOTE_FLOW_REQUIRED");
        }
        let e = self.read(id, "latest").await?;
        if action == Action::Challenge && !e.challenge_bound {
            return Err("CHALLENGE_INTENT_UNSUPPORTED");
        }
        if [Action::Draw, Action::CacheOutcome].contains(&action) {
            if let Some(reason) = crate::moderator::view::draw_request_hold(&e.snapshot) {
                return Err(reason);
            }
        }
        let input = ActionInput {
            action,
            case_id: id,
            voter: &self.voter,
            beneficiary: Some(&self.voter),
            expected_round: Some(round),
            commit_bound: false,
            expected_committee: None,
            expected_outcome: Some(outcome),
            commitment: None,
            vote: None,
            salt: None,
        };
        let data = prepare_action(
            self.profile.deployment.chain_id,
            &self.profile.deployment.moderation.address,
            &e.snapshot,
            e.eligibility,
            &input,
        )
        .map_err(|e| e.0)?;
        wallet::check(self.profile.deployment.chain_id, &self.voter).await?;
        self.current()?;
        if action == Action::Claim {
            let request = self
                .reserve(
                    &self.profile.deployment.moderation.address,
                    &data,
                    action.signature(),
                    Some(id),
                )
                .await?;
            waiting_for_wallet();
            return self
                .broadcast_reserved(
                    &self.profile.deployment.moderation.address,
                    &data,
                    action.signature(),
                    Some(id),
                    request,
                    #[cfg(feature = "isolated-moderator")]
                    0.0,
                )
                .await;
        }
        self.broadcast(
            &self.profile.deployment.moderation.address,
            &data,
            action.signature(),
            Some(id),
        )
        .await
    }
    pub async fn stake_action(&self, action: &str) -> Result<Broadcast> {
        self.profile
            .purpose
            .check_staking(action)
            .map_err(|e| e.0)?;
        self.current()?;
        let e = evidence::read_moderator(&self.profile, &self.voter).await?;
        self.current()?;
        let a = staking_actions(
            &e.moderator,
            e.source.timestamp,
            e.funds.stake_amount,
            e.funds.balance,
            e.funds.allowance,
        );
        let d = &self.profile.deployment;
        let (to, data) = match action {
            "approveStake" if a.approve_stake => (
                d.token.address.clone(),
                format!(
                    "{}{:0>64}{}",
                    swarm_core::selector("approve(address,uint256)"),
                    &d.stakes.address[2..],
                    e.funds.stake_amount.abi()
                ),
            ),
            "stake" if a.stake => (d.stakes.address.clone(), swarm_core::selector("stake()")),
            "withdraw" if a.withdraw => {
                (d.stakes.address.clone(), swarm_core::selector("withdraw()"))
            }
            _ => return Err("ACTION_UNAVAILABLE"),
        };
        wallet::check(d.chain_id, &self.voter).await?;
        self.current()?;
        self.broadcast(&to, &data, action, None).await
    }
    async fn reserve(
        &self,
        to: &str,
        data: &str,
        action: &str,
        id: Option<Uint256>,
    ) -> Result<usize> {
        self.current()?;
        crate::moderator::requests::begin(
            &self.profile,
            &self.voter,
            to,
            data,
            action,
            id.map(|v| v.to_decimal()),
            self.request_boundary.ok_or("REQUEST_BOUNDARY_REQUIRED")?,
        )
        .await
    }
    async fn broadcast(
        &self,
        to: &str,
        data: &str,
        action: &str,
        id: Option<Uint256>,
    ) -> Result<Broadcast> {
        let request = self.reserve(to, data, action, id).await?;
        self.broadcast_reserved(
            to,
            data,
            action,
            id,
            request,
            #[cfg(feature = "isolated-moderator")]
            0.0,
        )
        .await
    }
    async fn broadcast_reserved(
        &self,
        to: &str,
        data: &str,
        _action: &str,
        _id: Option<Uint256>,
        request: usize,
        #[cfg(feature = "isolated-moderator")] until: f64,
    ) -> Result<Broadcast> {
        if let Err(error) = self.current() {
            crate::moderator::requests::not_sent(&self.profile, &self.voter, request).await?;
            return Err(error);
        }
        // Success path: no journal IO, RPC read or timer before wallet disclosure.
        let boundary = self.request_boundary.ok_or("REQUEST_BOUNDARY_REQUIRED")?;
        let hash = match wallet::send_journaled(
            self.profile.deployment.chain_id,
            &self.voter,
            to,
            data,
            boundary.1,
            #[cfg(feature = "isolated-moderator")]
            until,
        )
        .await
        {
            Ok(hash) => hash,
            #[cfg(feature = "isolated-moderator")]
            Err("WALLET_NOT_DISPATCHED") => {
                crate::moderator::requests::not_sent(&self.profile, &self.voter, request).await?;
                return Err("WALLET_NOT_DISPATCHED");
            }
            Err("WALLET_REJECTED") => {
                crate::moderator::requests::rejected(&self.profile, &self.voter, request).await?;
                return Err("WALLET_REJECTED");
            }
            Err(_) => return Err("REQUEST_UNRESOLVED"),
        };
        let journal_saved =
            crate::moderator::requests::sent(&self.profile, &self.voter, request, &hash).await;
        // A wallet prompt can outlive a context change. Always preserve a valid
        // returned broadcast hash; a reset cannot cancel an already sent tx.
        #[cfg(not(feature = "isolated-moderator"))]
        let item = json!({"hash":hash,"action":_action,"caseId":_id.map(|v|v.to_decimal()),
            "chainId":self.profile.deployment.chain_id.to_string(),"contract":self.profile.deployment.moderation.address,
            "voter":self.voter,"at":Date::now()});
        #[cfg(not(feature = "isolated-moderator"))]
        let saved = save_public_transaction(item);
        #[cfg(feature = "isolated-moderator")]
        let saved = journal_saved;
        // Isolated history is derived from the journal. The standalone build
        // also retains its legacy history before optional RPC observation.
        // This runs after wallet disclosure, never between the reveal guard and send.
        // Capture the actual nonce while the original is still visible.
        let observed = if journal_saved.is_ok() && (self.active)() {
            crate::moderator::requests::observe(
                &self.profile,
                &hash,
                &self.voter,
                self.active.as_ref(),
            )
            .await
        } else {
            Ok(())
        };
        let warning = if !(self.active)() {
            Some("CONTEXT_CHANGED_AFTER_SEND")
        } else if journal_saved.is_err()
            || saved.is_err()
            || matches!(
                observed,
                Err("REQUEST_STORAGE_FAILED"
                    | "REQUEST_HISTORY_CONFLICT"
                    | "REQUEST_HISTORY_INVALID")
            )
        {
            Some("TRANSACTION_HISTORY_NOT_SAVED")
        } else {
            None
        };
        Ok(Broadcast { hash, warning })
    }
}
#[cfg(not(feature = "isolated-moderator"))]
fn save_public_transaction(item: Value) -> Result<()> {
    let storage = web_sys::window()
        .ok_or("STORAGE_FAILED")?
        .local_storage()
        .map_err(|_| "STORAGE_FAILED")?
        .ok_or("STORAGE_FAILED")?;
    let mut history: Vec<Value> = storage
        .get_item("moderator-public-transactions-v1")
        .map_err(|_| "STORAGE_FAILED")?
        .filter(|s| s.len() <= 128 * 1024)
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    history.push(item);
    if history.len() > 200 {
        history.drain(..history.len() - 200);
    }
    storage
        .set_item(
            "moderator-public-transactions-v1",
            &serde_json::to_string(&history).map_err(|_| "STORAGE_FAILED")?,
        )
        .map_err(|_| "STORAGE_FAILED")
}
#[cfg(feature = "isolated-moderator")]
fn history_rows(profile: &ModeratorProfile, voter: &str) -> Result<Vec<Value>> {
    Ok(crate::moderator::requests::load(profile, voter)?
        .into_iter()
        .filter_map(|r| {
            let hash = r.resolved_hash.or(r.hash)?;
            Some(json!({"hash":hash,"action":r.action,"caseId":r.case_id}))
        })
        .collect())
}
#[cfg(not(feature = "isolated-moderator"))]
fn history_rows(profile: &ModeratorProfile, voter: &str) -> Result<Vec<Value>> {
    let storage = web_sys::window()
        .ok_or("STORAGE_FAILED")?
        .local_storage()
        .map_err(|_| "STORAGE_FAILED")?
        .ok_or("STORAGE_FAILED")?;
    let Some(raw) = storage
        .get_item("moderator-public-transactions-v1")
        .map_err(|_| "STORAGE_FAILED")?
    else {
        return Ok(vec![]);
    };
    if raw.len() > 128 * 1024 {
        return Err("PUBLIC_HISTORY_INVALID");
    }
    let rows: Vec<Value> = serde_json::from_str(&raw).map_err(|_| "PUBLIC_HISTORY_INVALID")?;
    if rows.len() > 200 {
        return Err("PUBLIC_HISTORY_INVALID");
    }
    Ok(rows
        .into_iter()
        .filter(|r| {
            r["chainId"].as_str() == Some(profile.deployment.chain_id.to_string().as_str())
                && r["contract"]
                    .as_str()
                    .is_some_and(|s| s.eq_ignore_ascii_case(&profile.deployment.moderation.address))
                && r["voter"]
                    .as_str()
                    .is_some_and(|s| s.eq_ignore_ascii_case(voter))
        })
        .filter(|r| {
            r["hash"]
                .as_str()
                .filter(|s| {
                    s.len() == 66
                        && s.starts_with("0x")
                        && s[2..].bytes().all(|b| b.is_ascii_hexdigit())
                })
                .is_some()
        })
        .collect())
}
pub(crate) fn public_history(profile: &ModeratorProfile, voter: &str) -> Result<Vec<String>> {
    Ok(history_rows(profile, voter)?
        .iter()
        .map(|r| {
            format!(
                "{} · Case {}\n{}",
                r["action"].as_str().unwrap_or("Transaction"),
                r["caseId"].as_str().unwrap_or("not applicable"),
                r["hash"].as_str().unwrap_or("")
            )
        })
        .collect())
}
pub(crate) fn public_case_ids(profile: &ModeratorProfile, voter: &str) -> Result<Vec<Uint256>> {
    #[cfg(feature = "isolated-moderator")]
    let mut ids: Vec<Uint256> = Vec::new();
    #[cfg(not(feature = "isolated-moderator"))]
    let mut ids: Vec<Uint256> = history_rows(profile, voter)?
        .iter()
        .filter_map(|r| {
            r["caseId"]
                .as_str()
                .and_then(|id| Uint256::decimal(id).ok())
        })
        .collect();
    ids.extend(
        crate::moderator::requests::load(profile, voter)?
            .iter()
            .filter_map(|r| {
                r.case_id
                    .as_deref()
                    .and_then(|id| Uint256::decimal(id).ok())
            }),
    );
    ids.retain(|id| *id != Uint256::ZERO);
    Ok(ids)
}

pub(crate) async fn receipt(profile: &ModeratorProfile, hash: &str) -> Result<ReceiptResult> {
    check_receipt(profile, hash, None).await
}
pub(crate) async fn check_receipt(
    profile: &ModeratorProfile,
    hash: &str,
    target: Option<(&crate::moderator::requests::Request, &dyn Fn() -> bool)>,
) -> Result<ReceiptResult> {
    let observed;
    let target = if let Some((row, current)) = target {
        if !current() {
            return Err("CONTEXT_CHANGED");
        }
        // Capture the original nonce promptly, even when following a replacement.
        // A lookup failure cannot override the saved intent or prevent a receipt check.
        if let Some(original) = row.hash.as_deref().filter(|_| row.needs_nonce()) {
            let _ =
                crate::moderator::requests::observe(profile, original, &row.voter, current).await;
            if !current() {
                return Err("CONTEXT_CHANGED");
            }
            observed = crate::moderator::requests::load(profile, &row.voter)?
                .into_iter()
                .find(|saved| !saved.settled && saved.same_submission(row))
                .ok_or("REQUEST_HISTORY_CONFLICT")?;
            Some((&observed, current))
        } else {
            Some((row, current))
        }
    } else {
        None
    };
    // A supplied hash is a hint. A canonical receipt for the original
    // takes precedence, but missing original history cannot block recovery.
    let original = target
        .and_then(|(r, _)| r.hash.as_deref())
        .filter(|h| !h.eq_ignore_ascii_case(hash));
    let found = if let Some(saved) = original {
        let result = canonical_receipt(profile, saved).await;
        if target.is_some_and(|(_, current)| !current()) {
            return Err("CONTEXT_CHANGED");
        }
        match result {
            Ok(Some(receipt)) => Some((saved, receipt)),
            Ok(None) => canonical_receipt(profile, hash).await?.map(|r| (hash, r)),
            Err(error) => Some((hash, canonical_receipt(profile, hash).await?.ok_or(error)?)),
        }
    } else {
        canonical_receipt(profile, hash).await?.map(|r| (hash, r))
    };
    let Some((hash, (raw, number, status))) = found else {
        return Ok(ReceiptResult {
            hash: hash.into(),
            status: ReceiptStatus::Unavailable,
            block: None,
            journal_message: None,
        });
    };
    let journal_message = if let Some((row, current)) = target {
        crate::moderator::requests::reconcile(profile, row, hash, &raw, current).await?
    } else {
        // Inspecting an arbitrary hash must never change any account's journal.
        None
    };
    Ok(ReceiptResult {
        hash: hash.into(),
        status,
        block: Some(number),
        journal_message,
    })
}

async fn canonical_receipt(
    profile: &ModeratorProfile,
    hash: &str,
) -> Result<Option<(Value, u64, ReceiptStatus)>> {
    if hash.len() != 66
        || !hash.starts_with("0x")
        || !hash[2..].bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Err("INVALID_TRANSACTION_HASH");
    }
    let chain = rpc(profile, "eth_chainId", json!([])).await?;
    if crate::browser::transport::quantity(chain.as_str().ok_or("INVALID_RPC_RESULT")?)?
        != profile.deployment.chain_id
    {
        return Err("SOURCE_CHAIN_CHANGED");
    }

    let raw = rpc(profile, "eth_getTransactionReceipt", json!([hash])).await?;
    if raw.is_null() {
        check_receipt_chain(
            profile.deployment.chain_id,
            &rpc(profile, "eth_chainId", json!([])).await?,
        )?;
        return Ok(None);
    }
    let (number, _) = receipt_anchor(&raw, hash)?;
    let canonical = rpc(
        profile,
        "eth_getBlockByNumber",
        json!([format!("0x{number:x}"), false]),
    )
    .await?;
    let chain = rpc(profile, "eth_chainId", json!([])).await?;
    let status =
        canonical_receipt_status(&raw, hash, &canonical, profile.deployment.chain_id, &chain)?;
    Ok(Some((raw, number, status)))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ReceiptStatus {
    Unavailable,
    Confirmed,
    Reverted,
}

pub(crate) struct ReceiptResult {
    pub hash: String,
    pub status: ReceiptStatus,
    pub block: Option<u64>,
    pub journal_message: Option<&'static str>,
}

fn check_receipt_chain(expected: u64, observed: &Value) -> Result<()> {
    if crate::browser::transport::quantity(observed.as_str().ok_or("INVALID_RPC_RESULT")?)?
        != expected
    {
        return Err("SOURCE_CHAIN_CHANGED");
    }
    Ok(())
}

fn receipt_anchor(raw: &Value, hash: &str) -> Result<(u64, String)> {
    if raw["transactionHash"]
        .as_str()
        .is_none_or(|s| !s.eq_ignore_ascii_case(hash))
    {
        return Err("INVALID_RECEIPT");
    }
    let block_hash = raw["blockHash"].as_str().ok_or("INVALID_RECEIPT")?;
    if block_hash.len() != 66
        || !block_hash.starts_with("0x")
        || !block_hash[2..].bytes().all(|v| v.is_ascii_hexdigit())
        || block_hash[2..].bytes().all(|v| v == b'0')
    {
        return Err("INVALID_RECEIPT");
    }
    let number =
        crate::browser::transport::quantity(raw["blockNumber"].as_str().ok_or("INVALID_RECEIPT")?)
            .map_err(|_| "INVALID_RECEIPT")?;
    Ok((number, block_hash.to_ascii_lowercase()))
}

/// A successful status is a canonical observation, not a finality guarantee.
pub(crate) fn canonical_receipt_status(
    raw: &Value,
    hash: &str,
    canonical: &Value,
    expected_chain: u64,
    observed_chain: &Value,
) -> Result<ReceiptStatus> {
    let (number, block_hash) = receipt_anchor(raw, hash)?;
    check_receipt_chain(expected_chain, observed_chain)?;
    if canonical["hash"]
        .as_str()
        .is_none_or(|v| !v.eq_ignore_ascii_case(&block_hash))
        || canonical["number"]
            .as_str()
            .and_then(|v| crate::browser::transport::quantity(v).ok())
            != Some(number)
    {
        return Err("RECEIPT_BLOCK_CHANGED");
    }
    match raw["status"].as_str() {
        Some("0x1") => Ok(ReceiptStatus::Confirmed),
        Some("0x0") => Ok(ReceiptStatus::Reverted),
        _ => Err("INVALID_RECEIPT"),
    }
}
