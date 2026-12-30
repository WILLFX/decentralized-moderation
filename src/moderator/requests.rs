//! Write-ahead public send intents. Never persist calldata, vote choices or salts.
//! All writers run under the moderator Web Lock held by controls::coordinated.
use crate::browser::{
    transport::{quantity, rpc},
    BrowserResult as Result,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use swarm_core::ModeratorProfile;

const LIMIT: usize = 2000;
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Request {
    // v1: nonce is the pre-send estimate. v2: verified against the saved hash.
    version: u8,
    pub chain: u64,
    pub contract: String,
    pub voter: String,
    pub to: String,
    pub action: String,
    pub case_id: Option<String>,
    digest: String,
    pub nonce: u64,
    pub after_block: u64,
    pub hash: Option<String>,
    pub settled: bool,
    pub resolved_hash: Option<String>,
    outcome: Option<String>,
    rejected: bool,
    #[serde(default)]
    not_sent: bool,
}
fn hex(value: &str, bytes: usize) -> bool {
    value.len() == 2 + bytes * 2
        && value.starts_with("0x")
        && value[2..].bytes().all(|b| b.is_ascii_hexdigit())
}
fn digest(data: &str) -> Result<String> {
    if !data.starts_with("0x") || data.len() < 10 {
        return Err("REQUEST_INVALID");
    }
    Ok(swarm_core::keccak256_hex(
        &hex::decode(&data[2..]).map_err(|_| "REQUEST_INVALID")?,
    ))
}
impl Request {
    pub(crate) fn needs_nonce(&self) -> bool {
        self.version == 1 && self.hash.is_some() && !self.settled
    }
    pub(crate) fn staking(&self) -> bool {
        self.case_id.is_none()
            && matches!(self.action.as_str(), "approveStake" | "stake" | "withdraw")
    }
    pub(crate) fn unsent(&self) -> bool {
        self.settled && (self.rejected || self.not_sent)
    }
    pub(crate) fn same_submission(&self, other: &Self) -> bool {
        self.chain == other.chain
            && self.contract == other.contract
            && self.voter == other.voter
            && self.to == other.to
            && self.action == other.action
            && self.case_id == other.case_id
            && self.digest == other.digest
            && self.after_block == other.after_block
            && self.hash == other.hash
    }
    /// Presentation reads the recorded resolution; this never resolves a request.
    pub(crate) fn resolved_outcome(&self) -> Option<&str> {
        if self.settled {
            self.outcome.as_deref()
        } else {
            None
        }
    }

    fn validate(&self, p: &ModeratorProfile, voter: &str) -> Result<()> {
        if ![1, 2].contains(&self.version)
            || (self.version == 2 && (self.hash.is_none() || self.rejected || self.not_sent))
            || self.chain != p.deployment.chain_id
            || !self
                .contract
                .eq_ignore_ascii_case(&p.deployment.moderation.address)
            || !self.voter.eq_ignore_ascii_case(voter)
            || !hex(&self.voter, 20)
            || !hex(&self.to, 20)
            || !hex(&self.digest, 32)
            || self.action.is_empty()
            || self.action.len() > 64
            || self
                .case_id
                .as_ref()
                .is_some_and(|v| swarm_core::moderator::Uint256::decimal(v).is_err())
            || self.hash.as_ref().is_some_and(|v| !hex(v, 32))
            || self.resolved_hash.as_ref().is_some_and(|v| !hex(v, 32))
            || (!self.settled && (self.resolved_hash.is_some() || self.outcome.is_some()))
            || (self.settled
                && !self.rejected
                && !self.not_sent
                && !matches!(
                    self.outcome.as_deref(),
                    Some("confirmed" | "reverted" | "cancelled")
                ))
            || (self.settled && self.resolved_hash.is_none() && !self.rejected && !self.not_sent)
            || self.rejected && self.not_sent
            || ((self.rejected || self.not_sent)
                && (!self.settled
                    || self.hash.is_some()
                    || self.resolved_hash.is_some()
                    || self.outcome.is_some()))
        {
            return Err("REQUEST_HISTORY_INVALID");
        }
        Ok(())
    }
    fn finish_without_send(&mut self, rejected: bool) -> Result<()> {
        if self.settled || self.hash.is_some() || self.resolved_hash.is_some() {
            return Err("REQUEST_HISTORY_CONFLICT");
        }
        self.rejected = rejected;
        self.not_sent = !rejected;
        self.settled = true;
        Ok(())
    }
    fn matches(&self, tx: &Value, hash: &str, block: u64, anchor: &str) -> Result<()> {
        let eq = |field: &str, expected: &str| {
            tx[field]
                .as_str()
                .is_some_and(|v| v.eq_ignore_ascii_case(expected))
        };
        if !eq("hash", hash)
            || !eq("from", &self.voter)
            || !eq("to", &self.to)
            || !eq("blockHash", anchor)
            || quantity(
                tx["blockNumber"]
                    .as_str()
                    .ok_or("REQUEST_TRANSACTION_MISMATCH")?,
            )? != block
            || quantity(tx["value"].as_str().ok_or("REQUEST_TRANSACTION_MISMATCH")?)? != 0
            || digest(tx["input"].as_str().ok_or("REQUEST_TRANSACTION_MISMATCH")?)? != self.digest
            || block <= self.after_block
            || self
                .hash
                .as_ref()
                .is_some_and(|v| !v.eq_ignore_ascii_case(hash))
            || (self.hash.is_none() || self.version == 2)
                && quantity(tx["nonce"].as_str().ok_or("REQUEST_TRANSACTION_MISMATCH")?)?
                    != self.nonce
        {
            return Err("REQUEST_TRANSACTION_MISMATCH");
        }
        Ok(())
    }
    fn exact_intent(&self, tx: &Value, hash: &str) -> bool {
        let eq = |field: &str, expected: &str| {
            tx[field]
                .as_str()
                .is_some_and(|v| v.eq_ignore_ascii_case(expected))
        };
        eq("hash", hash)
            && eq("from", &self.voter)
            && eq("to", &self.to)
            && tx["value"].as_str().and_then(|v| quantity(v).ok()) == Some(0)
            && tx["input"].as_str().and_then(|v| digest(v).ok()).as_deref()
                == Some(self.digest.as_str())
    }
    fn observed_nonce(&self, tx: &Value) -> Result<u64> {
        let hash = self.hash.as_deref().ok_or("REQUEST_ORIGINAL_UNAVAILABLE")?;
        if !self.exact_intent(tx, hash) {
            return Err("REQUEST_TRANSACTION_MISMATCH");
        }
        let nonce = quantity(tx["nonce"].as_str().ok_or("REQUEST_TRANSACTION_MISMATCH")?)?;
        if self.version == 2 && self.nonce != nonce {
            return Err("REQUEST_TRANSACTION_MISMATCH");
        }
        Ok(nonce)
    }
    /// Replacement proof keeps the wallet-returned hash as the original identity.
    /// A hashless request can only use its locally observed nonce and start block.
    fn replacement(
        &self,
        original: Option<&Value>,
        tx: &Value,
        hash: &str,
        block: u64,
        anchor: &str,
    ) -> Result<bool> {
        let nonce = match &self.hash {
            Some(_) if self.version == 2 => self.nonce,
            Some(saved) => {
                let old = original
                    .filter(|v| self.exact_intent(v, saved))
                    .ok_or("REQUEST_ORIGINAL_UNAVAILABLE")?;
                self.observed_nonce(old)?
            }
            None => self.nonce,
        };
        let eq = |field: &str, expected: &str| {
            tx[field]
                .as_str()
                .is_some_and(|v| v.eq_ignore_ascii_case(expected))
        };
        if !eq("hash", hash)
            || !eq("from", &self.voter)
            || !eq("blockHash", anchor)
            || quantity(
                tx["blockNumber"]
                    .as_str()
                    .ok_or("REQUEST_TRANSACTION_MISMATCH")?,
            )? != block
            || quantity(tx["nonce"].as_str().ok_or("REQUEST_TRANSACTION_MISMATCH")?)? != nonce
            || block <= self.after_block
        {
            return Err("REQUEST_TRANSACTION_MISMATCH");
        }
        let cancelled = eq("to", &self.voter)
            && tx["input"].as_str() == Some("0x")
            && tx["value"].as_str().and_then(|v| quantity(v).ok()) == Some(0);
        if !cancelled && !self.exact_intent(tx, hash) {
            return Err("REQUEST_TRANSACTION_MISMATCH");
        }
        Ok(cancelled)
    }
}
#[cfg(feature = "isolated-moderator")]
mod isolated {
    use wasm_bindgen::prelude::*;
    #[wasm_bindgen]
    extern "C" {
        #[wasm_bindgen(catch, js_namespace = moderatorJournal, js_name = read)]
        pub fn read(contract: &str, voter: &str) -> Result<Option<String>, JsValue>;
        #[wasm_bindgen(catch, js_namespace = moderatorJournal, js_name = save)]
        pub async fn save(contract: &str, voter: &str, raw: &str) -> Result<JsValue, JsValue>;
    }
}
#[cfg(not(feature = "isolated-moderator"))]
fn storage() -> Result<web_sys::Storage> {
    web_sys::window()
        .ok_or("REQUEST_STORAGE_FAILED")?
        .local_storage()
        .map_err(|_| "REQUEST_STORAGE_FAILED")?
        .ok_or("REQUEST_STORAGE_FAILED")
}
#[cfg(not(feature = "isolated-moderator"))]
fn key(p: &ModeratorProfile, voter: &str) -> String {
    format!(
        "moderator-requests-v1:{}:{}:{}",
        p.deployment.chain_id,
        p.deployment.moderation.address.to_ascii_lowercase(),
        voter.to_ascii_lowercase()
    )
}
pub(crate) fn load(p: &ModeratorProfile, voter: &str) -> Result<Vec<Request>> {
    #[cfg(feature = "isolated-moderator")]
    let raw = isolated::read(
        &p.deployment.moderation.address.to_ascii_lowercase(),
        &voter.to_ascii_lowercase(),
    )
    .map_err(|_| "REQUEST_STORAGE_FAILED")?;
    #[cfg(not(feature = "isolated-moderator"))]
    let raw = storage()?
        .get_item(&key(p, voter))
        .map_err(|_| "REQUEST_STORAGE_FAILED")?;
    let Some(raw) = raw else {
        return Ok(vec![]);
    };
    parse(&raw, p, voter)
}
fn parse(raw: &str, p: &ModeratorProfile, voter: &str) -> Result<Vec<Request>> {
    if raw.len() > 2 * 1024 * 1024 {
        return Err("REQUEST_HISTORY_INVALID");
    }
    let rows: Vec<Request> = serde_json::from_str(raw).map_err(|_| "REQUEST_HISTORY_INVALID")?;
    if rows.len() > LIMIT || rows.iter().filter(|r| !r.settled).count() > 1 {
        return Err("REQUEST_HISTORY_INVALID");
    }
    for row in &rows {
        row.validate(p, voter)?;
    }
    Ok(rows)
}
async fn save(p: &ModeratorProfile, voter: &str, rows: &[Request]) -> Result<()> {
    let raw = serde_json::to_string(rows).map_err(|_| "REQUEST_STORAGE_FAILED")?;
    parse(&raw, p, voter)?;
    #[cfg(feature = "isolated-moderator")]
    isolated::save(
        &p.deployment.moderation.address.to_ascii_lowercase(),
        &voter.to_ascii_lowercase(),
        &raw,
    )
    .await
    .map_err(|_| "REQUEST_STORAGE_FAILED")?;
    #[cfg(not(feature = "isolated-moderator"))]
    {
        let s = storage()?;
        let k = key(p, voter);
        s.set_item(&k, &raw).map_err(|_| "REQUEST_STORAGE_FAILED")?;
        if s.get_item(&k)
            .map_err(|_| "REQUEST_STORAGE_FAILED")?
            .as_deref()
            != Some(&raw)
        {
            return Err("REQUEST_STORAGE_FAILED");
        }
    }
    Ok(())
}
pub(crate) async fn locked<T: 'static, F>(operation: impl Fn() -> F + 'static) -> Result<T>
where
    F: std::future::Future<Output = Result<T>> + 'static,
{
    crate::browser::coordination::run_if_available(
        "swarm-moderator-requests-v1",
        crate::browser::coordination::Errors {
            unavailable: "REQUEST_COORDINATION_UNAVAILABLE",
            busy: "REQUEST_BUSY_IN_ANOTHER_TAB",
            failed: "REQUEST_COORDINATION_FAILED",
        },
        operation,
    )
    .await?
}

// Saved results are historical context. Only unresolved requests block a new send.
#[derive(Default)]
pub(crate) struct Family {
    pub pending: Option<(ModeratorProfile, Request)>,
    pub last_stake: Option<Request>,
    pub finalized_reveal: bool,
    pub finalized_refund: bool,
}
pub(crate) fn family(p: &ModeratorProfile, voter: &str) -> Result<Family> {
    family_for_case(p, voter, None)
}

pub(crate) fn family_for_case(
    p: &ModeratorProfile,
    voter: &str,
    case: Option<String>,
) -> Result<Family> {
    let mut snapshot = Family::default();
    let mut collect = |profile: &ModeratorProfile| -> Result<()> {
        let rows = load(profile, voter)?;
        // Only the selected deployment can prove a reveal for this case number.
        if case.is_some()
            && profile
                .deployment
                .moderation
                .address
                .eq_ignore_ascii_case(&p.deployment.moderation.address)
        {
            snapshot.finalized_reveal = rows.iter().any(|r| {
                r.case_id == case
                    && r.action == "reveal"
                    && r.resolved_outcome() == Some("confirmed")
                    && r.resolved_hash.is_some()
            });
            snapshot.finalized_refund = rows.iter().any(|r| {
                use swarm_core::moderator::{encode_action, Action, Uint256};
                if r.case_id != case || r.action != Action::WithdrawRefund.signature()
                    || !r.to.eq_ignore_ascii_case(&p.deployment.moderation.address)
                    || r.resolved_outcome() != Some("confirmed") || r.resolved_hash.is_none()
                {
                    return false;
                }
                r.case_id.as_deref().and_then(|v| Uint256::decimal(v).ok())
                    .and_then(|id| encode_action(Action::WithdrawRefund, id, &[]).ok())
                    .and_then(|data| digest(&data).ok())
                    .is_some_and(|expected| expected == r.digest)
            });
        }
        if let Some(last) = rows
            .iter()
            .rev()
            .find(|r| r.staking() && r.settled && r.resolved_hash.is_some())
        {
            if snapshot
                .last_stake
                .as_ref()
                .is_none_or(|saved| last.after_block > saved.after_block)
            {
                snapshot.last_stake = Some(last.clone());
            }
        }
        if snapshot.pending.is_none() {
            snapshot.pending = rows
                .into_iter()
                .find(|r| !r.settled)
                .map(|r| (profile.clone(), r));
        }
        Ok(())
    };
    collect(p)?;
    if let Some(family) = &p.deployment.persistent {
        for version in &family.versions {
            let address = &version.moderation.address;
            if !address.eq_ignore_ascii_case(&p.deployment.moderation.address) {
                collect(&swarm_core::versioning::select(p, address).map_err(|e| e.0)?)?;
            }
        }
    }
    Ok(snapshot)
}
pub(crate) fn blocking(
    p: &ModeratorProfile,
    voter: &str,
) -> Result<Option<(ModeratorProfile, Request)>> {
    Ok(family(p, voter)?.pending)
}
pub(crate) fn ensure_clear(p: &ModeratorProfile, voter: &str) -> Result<()> {
    send_gate(p, blocking(p, voter))
}

fn send_gate(
    p: &ModeratorProfile,
    state: Result<Option<(ModeratorProfile, Request)>>,
) -> Result<()> {
    if let Some((origin, _)) = state? {
        return Err(
            if origin
                .deployment
                .moderation
                .address
                .eq_ignore_ascii_case(&p.deployment.moderation.address)
            {
                "REQUEST_UNRESOLVED"
            } else {
                "OTHER_VERSION_REQUEST_UNRESOLVED"
            },
        );
    }
    Ok(())
}
pub(crate) async fn boundary(p: &ModeratorProfile, voter: &str) -> Result<(u64, u64)> {
    ensure_clear(p, voter)?;
    let block = rpc(p, "eth_getBlockByNumber", json!(["latest", false])).await?;
    let nonce = rpc(p, "eth_getTransactionCount", json!([voter, "pending"])).await?;
    let chain = rpc(p, "eth_chainId", json!([])).await?;
    if quantity(chain.as_str().ok_or("INVALID_RPC_RESULT")?)? != p.deployment.chain_id {
        return Err("SOURCE_CHAIN_CHANGED");
    }
    Ok((
        quantity(block["number"].as_str().ok_or("INVALID_RPC_RESULT")?)?,
        quantity(nonce.as_str().ok_or("INVALID_RPC_RESULT")?)?,
    ))
}
pub(crate) async fn begin(
    p: &ModeratorProfile,
    voter: &str,
    to: &str,
    data: &str,
    action: &str,
    case_id: Option<String>,
    boundary: (u64, u64),
) -> Result<usize> {
    ensure_clear(p, voter)?;
    let mut rows = load(p, voter)?;
    // Append order is reservation order. Remove only resolved public requests,
    // and persist pruning together with the new intent before any wallet send.
    while rows.len() >= LIMIT {
        let oldest = rows
            .iter()
            .position(|r| r.settled)
            .ok_or("REQUEST_HISTORY_FULL")?;
        rows.remove(oldest);
    }
    let index = rows.len();
    rows.push(Request {
        version: 1,
        chain: p.deployment.chain_id,
        contract: p.deployment.moderation.address.to_ascii_lowercase(),
        voter: voter.to_ascii_lowercase(),
        to: to.to_ascii_lowercase(),
        action: action.into(),
        case_id,
        digest: digest(data)?,
        nonce: boundary.1,
        after_block: boundary.0,
        hash: None,
        settled: false,
        resolved_hash: None,
        outcome: None,
        rejected: false,
        not_sent: false,
    });
    save(p, voter, &rows).await?;
    Ok(index)
}
async fn without_send(
    p: &ModeratorProfile,
    voter: &str,
    index: usize,
    rejected: bool,
) -> Result<()> {
    let mut rows = load(p, voter)?;
    rows.get_mut(index)
        .ok_or("REQUEST_HISTORY_CONFLICT")?
        .finish_without_send(rejected)?;
    save(p, voter, &rows).await
}
pub(crate) async fn rejected(p: &ModeratorProfile, voter: &str, index: usize) -> Result<()> {
    without_send(p, voter, index, true).await
}
/// Only the caller's still-running, pre-disclosure control flow can prove this.
/// A page reload, missing receipt or latest chain absence must never call it.
pub(crate) async fn not_sent(p: &ModeratorProfile, voter: &str, index: usize) -> Result<()> {
    without_send(p, voter, index, false).await
}
pub(crate) async fn sent(
    p: &ModeratorProfile,
    voter: &str,
    index: usize,
    hash: &str,
) -> Result<()> {
    let mut rows = load(p, voter)?;
    let row = rows
        .get_mut(index)
        .filter(|r| !r.settled && r.hash.is_none())
        .ok_or("REQUEST_HISTORY_CONFLICT")?;
    row.hash = Some(hash.into());
    save(p, voter, &rows).await
}
/// Best-effort after broadcast; also retried by explicit receipt checks.
/// A null lookup never authorizes clearing a request or substituting its estimate.
pub(crate) async fn observe(
    p: &ModeratorProfile,
    hash: &str,
    owner: &str,
    current: &dyn Fn() -> bool,
) -> Result<()> {
    let chain = rpc(p, "eth_chainId", json!([])).await?;
    if quantity(chain.as_str().ok_or("INVALID_RPC_RESULT")?)? != p.deployment.chain_id {
        return Err("SOURCE_CHAIN_CHANGED");
    }
    let tx = rpc(p, "eth_getTransactionByHash", json!([hash])).await?;
    if tx.is_null() {
        return Ok(());
    }
    if !tx["chainId"].is_null()
        && quantity(tx["chainId"].as_str().ok_or("INVALID_RPC_RESULT")?)? != p.deployment.chain_id
    {
        return Err("SOURCE_CHAIN_CHANGED");
    }
    let voter = tx["from"].as_str().ok_or("INVALID_RPC_RESULT")?;
    if !hex(voter, 20) || !voter.eq_ignore_ascii_case(owner) || !current() {
        return Err("INVALID_RPC_RESULT");
    }
    let mut rows = load(p, voter)?;
    let before = rows.clone();
    let Some(row) = rows.iter_mut().find(|r| {
        !r.settled
            && r.hash
                .as_deref()
                .is_some_and(|v| v.eq_ignore_ascii_case(hash))
    }) else {
        return Ok(());
    };
    let nonce = row.observed_nonce(&tx)?;
    let chain = rpc(p, "eth_chainId", json!([])).await?;
    if quantity(chain.as_str().ok_or("INVALID_RPC_RESULT")?)? != p.deployment.chain_id {
        return Err("SOURCE_CHAIN_CHANGED");
    }
    if !current() || load(p, voter)? != before {
        return Err("CONTEXT_CHANGED");
    }
    if row.version == 1 {
        row.nonce = nonce;
        row.version = 2;
        save(p, voter, &rows).await?;
    }
    Ok(())
}
/// The journal entry, not the supplied hash or the selected screen, owns recovery.
pub(crate) async fn reconcile(
    p: &ModeratorProfile,
    expected: &Request,
    hash: &str,
    receipt: &Value,
    current: &dyn Fn() -> bool,
) -> Result<Option<&'static str>> {
    expected.validate(p, &expected.voter)?;
    if expected.settled
        || (!expected.staking()
            && (expected.case_id.is_none()
                || !expected
                    .to
                    .eq_ignore_ascii_case(&p.deployment.moderation.address)))
    {
        return Err("REQUEST_TRANSACTION_MISMATCH");
    }
    if !current() {
        return Err("CONTEXT_CHANGED");
    }
    let tx = rpc(p, "eth_getTransactionByHash", json!([hash])).await?;
    let voter = tx["from"].as_str().ok_or("INVALID_RPC_RESULT")?;
    if !hex(voter, 20) {
        return Err("INVALID_RPC_RESULT");
    }
    // Cancellation is still required to prove the exact original nonce and
    // request boundary in replacement() below.
    let cancel = tx["to"]
        .as_str()
        .is_some_and(|a| a.eq_ignore_ascii_case(voter))
        && tx["input"] == "0x"
        && tx["value"] == "0x0"
        && expected
            .hash
            .as_deref()
            .is_none_or(|h| !hash.eq_ignore_ascii_case(h));
    if expected.staking() || cancel {
        let row = expected;
        let destination = if !row.staking() {
            &p.deployment.moderation.address
        } else if row.action == "approveStake" {
            &p.deployment.token.address
        } else {
            &p.deployment.stakes.address
        };
        if !voter.eq_ignore_ascii_case(&row.voter)
            || !row.to.eq_ignore_ascii_case(destination)
            || receipt["from"]
                .as_str()
                .is_none_or(|s| !s.eq_ignore_ascii_case(voter))
            || receipt["to"]
                .as_str()
                .zip(tx["to"].as_str())
                .is_none_or(|(a, b)| !a.eq_ignore_ascii_case(b))
            || quantity(
                tx["chainId"]
                    .as_str()
                    .ok_or("REQUEST_TRANSACTION_MISMATCH")?,
            )? != row.chain
        {
            return Err("REQUEST_TRANSACTION_MISMATCH");
        }
    } else {
        let id = swarm_core::moderator::Uint256::decimal(
            expected
                .case_id
                .as_deref()
                .ok_or("REQUEST_TRANSACTION_MISMATCH")?,
        )
        .map_err(|_| "REQUEST_TRANSACTION_MISMATCH")?;
        let data = tx["input"].as_str().ok_or("REQUEST_TRANSACTION_MISMATCH")?;
        let commit_selector = (data.len() == 138
            && data.get(..10).is_some_and(|s| {
                s.eq_ignore_ascii_case(&swarm_core::selector("commit(uint256,bytes32)"))
            }))
            || (data.len() == 202
                && data.get(..10).is_some_and(|s| {
                    s.eq_ignore_ascii_case(&swarm_core::selector("commit(uint256,uint8,bytes32)"))
                }));
        let claim_selector = data.len() == 138
            && data.get(..10).is_some_and(|s| {
                s.eq_ignore_ascii_case(&swarm_core::selector("claim(uint256,address)"))
            })
            && data.get(74..138).is_some_and(|word| {
                word.eq_ignore_ascii_case(&format!("{:0>64}", &expected.voter[2..]))
            });
        let selector_ok = match expected.action.as_str() {
            "commit" => commit_selector,
            "claim(uint256,address)" => claim_selector,
            "reveal" => {
                data.len() == 202
                    && data.get(..10).is_some_and(|v| {
                        v.eq_ignore_ascii_case(&swarm_core::selector(
                            "reveal(uint256,uint8,bytes32)",
                        ))
                    })
            }
            signature => {
                use swarm_core::moderator::Action::*;
                [
                    Challenge,
                    CloseCommitA,
                    CloseCommitB,
                    CloseReveal,
                    Draw,
                    CacheOutcome,
                    ExpireOutcome,
                    CloseChallenge,
                    WithdrawRefund,
                ]
                .iter()
                .any(|a| a.signature() == signature)
                    && data
                        .get(..10)
                        .is_some_and(|v| v.eq_ignore_ascii_case(&swarm_core::selector(signature)))
            }
        };
        if !voter.eq_ignore_ascii_case(&expected.voter)
            || receipt["from"]
                .as_str()
                .is_none_or(|v| !v.eq_ignore_ascii_case(&expected.voter))
            || receipt["to"]
                .as_str()
                .is_none_or(|v| !v.eq_ignore_ascii_case(&expected.to))
            || !selector_ok
            || data
                .get(10..74)
                .is_none_or(|word| !word.eq_ignore_ascii_case(&id.abi()))
            || quantity(
                tx["chainId"]
                    .as_str()
                    .ok_or("REQUEST_TRANSACTION_MISMATCH")?,
            )? != expected.chain
        {
            return Err("REQUEST_TRANSACTION_MISMATCH");
        }
    }
    let mut rows = load(p, voter)?;
    let original = rows.clone();
    let index = rows
        .iter()
        .position(|r| !r.settled && r == expected)
        .ok_or("REQUEST_HISTORY_CONFLICT")?;
    let block = quantity(receipt["blockNumber"].as_str().ok_or("INVALID_RECEIPT")?)?;
    let anchor = receipt["blockHash"].as_str().ok_or("INVALID_RECEIPT")?;
    let mut observed_nonce = None;
    let cancelled = if rows[index]
        .hash
        .as_ref()
        .is_some_and(|v| v.eq_ignore_ascii_case(hash))
    {
        rows[index].matches(&tx, hash, block, anchor)?;
        observed_nonce = Some(rows[index].observed_nonce(&tx)?);
        false
    } else {
        let original = match &rows[index].hash {
            Some(_) if rows[index].version == 2 => None,
            Some(saved) => Some(rpc(p, "eth_getTransactionByHash", json!([saved])).await?),
            None => None,
        };
        let cancelled = rows[index].replacement(original.as_ref(), &tx, hash, block, anchor)?;
        if let Some(original) = original.as_ref() {
            observed_nonce = Some(rows[index].observed_nonce(original)?);
        }
        cancelled
    };
    let finalized = rpc(p, "eth_getBlockByNumber", json!(["finalized", false])).await?;
    let final_height = quantity(
        finalized["number"]
            .as_str()
            .ok_or("FINALITY_NOT_AVAILABLE")?,
    )?;
    // Recheck the mined anchor after the finality read and before writing any resolution.
    let canonical = rpc(
        p,
        "eth_getBlockByNumber",
        json!([format!("0x{block:x}"), false]),
    )
    .await?;
    let chain = rpc(p, "eth_chainId", json!([])).await?;
    let status = crate::moderator::workflow::canonical_receipt_status(
        receipt,
        hash,
        &canonical,
        p.deployment.chain_id,
        &chain,
    )?;
    if !current() || load(p, voter)? != original {
        return Err("CONTEXT_CHANGED");
    }
    if let Some(nonce) = observed_nonce {
        rows[index].nonce = nonce;
        rows[index].version = 2;
    }
    let outcome = confirmed_outcome(status, block, final_height, cancelled);
    if outcome.is_err() && observed_nonce.is_some() {
        save(p, voter, &rows).await?;
    }
    rows[index].outcome = Some(outcome?.into());
    rows[index].resolved_hash = Some(hash.into());
    rows[index].settled = true;
    save(p, voter, &rows).await?;
    Ok(cancelled.then_some(
        "Same-nonce cancellation verified. Refresh current evidence before another action.",
    ))
}
fn confirmed_outcome(
    status: crate::moderator::workflow::ReceiptStatus,
    block: u64,
    final_height: u64,
    cancelled: bool,
) -> Result<&'static str> {
    use crate::moderator::workflow::ReceiptStatus;
    if final_height < block {
        return Err("REQUEST_WAIT_FINALITY");
    }
    match status {
        ReceiptStatus::Unavailable => Err("INVALID_RECEIPT"),
        _ if cancelled => Ok("cancelled"),
        ReceiptStatus::Confirmed => Ok("confirmed"),
        ReceiptStatus::Reverted => Ok("reverted"),
    }
}
pub(crate) fn label(action: &str) -> &'static str {
    match action {
        "approveStake" => "stake approval",
        "stake" => "stake",
        "withdraw" => "stake withdrawal",
        "commit" => "vote commitment",
        "reveal" => "vote reveal",
        "closeCommitA(uint256)" => "first committee close",
        "closeCommitB(uint256)" => "second committee close",
        "closeReveal(uint256)" => "reveal close",
        "draw(uint256)" => "outcome draw",
        "cacheOutcome(uint256)" => "save original draw hash",
        "expireOutcome(uint256,uint8,uint40)" => "complete expired draw",
        "closeChallenge(uint256)" => "case finalization",
        "challenge(uint256,uint8,uint8)" | "challenge(uint256)" => "outcome challenge",
        "claim(uint256,address)" => "vote settlement",
        "withdrawRefund(uint256)" => "fee refund",
        _ => "moderator transaction",
    }
}
pub(crate) fn summary(row: &Request) -> String {
    let case = row
        .case_id
        .as_ref()
        .map(|id| format!(" for case {id}"))
        .unwrap_or_default();
    format!(
        "Unfinished {}{case}. Check it before sending again.",
        label(&row.action)
    )
}
