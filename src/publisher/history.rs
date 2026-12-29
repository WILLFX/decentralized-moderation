use super::*;
use std::{cell::Cell, collections::BTreeMap};

#[derive(Default)]
pub(super) struct Journal {
    entries: RefCell<BTreeMap<String, Entry>>,
    write_lock: Cell<bool>,
    pending: RefCell<Option<PendingIntent>>,
}

#[derive(Default)]
struct Entry {
    base: Vec<Value>,
    cached: Option<Vec<Value>>,
    fault: bool,
}

#[derive(Clone)]
pub(super) struct PendingIntent {
    pub record: Value,
    pub context_changed: bool,
    pub display: Option<swarm_core::Display>,
}

pub(super) struct WalletRequest {
    journal: Rc<Journal>,
    profile: ModeratorProfile,
    account: String,
    records: Vec<Value>,
}

impl WalletRequest {
    pub fn record(&self) -> &Value {
        self.records.last().unwrap()
    }

    async fn save(&self) -> bool {
        let saved = self
            .journal
            .save(&self.profile, &self.account, &self.records)
            .await
            .is_ok();
        // Retain the wallet result even when its durable save fails.
        if let Some(pending) = self.journal.pending.borrow_mut().as_mut() {
            pending.record = self.record().clone();
        }
        saved
    }

    pub async fn failed(&mut self, error: &str) {
        self.records.last_mut().unwrap()["state"] = json!(if matches!(
            error,
            "WALLET_REJECTED" | "WALLET_NOT_DISPATCHED"
        ) {
            "rejected"
        } else {
            "unknown"
        });
        self.save().await;
    }

    pub async fn broadcast(&mut self, hash: &str) -> bool {
        let record = self.records.last_mut().unwrap();
        record["state"] = json!("unchecked");
        record["hash"] = json!(hash);
        self.save().await
    }

    pub async fn observed_nonce(&mut self, nonce: String) -> bool {
        self.records.last_mut().unwrap()["nonce"] = json!(nonce);
        self.save().await
    }
}

pub(super) fn submission(record: &Value) -> bool {
    matches!(record["action"].as_str(), Some("submit" | "remove"))
}

pub(super) fn resolved(record: &Value) -> bool {
    ["confirmed", "failed", "cancelled", "rejected"]
        .contains(&record["state"].as_str().unwrap_or(""))
}

pub(super) fn imported_decline(record: &Value) -> bool {
    record["importedDecline"] == true
        && record["action"] == "approve"
        && record["hash"].is_null()
        && record["state"] == "unknown"
}
/// Payment admission is distinct from proven receipt resolution and archiving.
pub(super) fn blocks_payment(record: &Value) -> bool {
    !resolved(record) && !(imported_decline(record) && record["declineAcknowledged"] == true)
}

pub(super) fn uncertain_without_hash(record: &Value) -> bool {
    record["hash"].is_null()
        && ["requesting", "unknown"].contains(&record["state"].as_str().unwrap_or(""))
}

pub(super) fn recovery_hash(record: &Value) -> Option<&str> {
    record["resolution"]["hash"]
        .as_str()
        .or(record["candidateHash"].as_str())
        .or(record["hash"].as_str())
}

impl Journal {
    fn entry(&self, key: &str) -> std::cell::RefMut<'_, Entry> {
        std::cell::RefMut::map(self.entries.borrow_mut(), |entries| {
            entries.entry(key.into()).or_default()
        })
    }

    pub fn has_faults(&self) -> bool {
        self.entries.borrow().values().any(|entry| entry.fault)
    }

    pub fn has_fault(&self, p: &ModeratorProfile, who: &str) -> bool {
        self.entries
            .borrow()
            .get(&key(p, who))
            .is_some_and(|entry| entry.fault)
    }

    pub fn pending(&self) -> Option<PendingIntent> {
        self.pending.borrow().clone()
    }

    pub fn context_changed(&self) {
        if let Some(pending) = self.pending.borrow_mut().as_mut() {
            if pending.record["state"] == "requesting" {
                pending.context_changed = true;
            }
        }
    }

    pub fn begin_wallet(&self, record: &Value, display: Option<swarm_core::Display>) {
        *self.pending.borrow_mut() = Some(PendingIntent {
            record: record.clone(),
            context_changed: false,
            display,
        });
    }

    pub fn update_pending(&self, record: &Value) {
        if let Some(pending) = self.pending.borrow_mut().as_mut() {
            if recovery::identity(&pending.record) == recovery::identity(record) {
                pending.record = record.clone();
            }
        }
    }

    pub async fn reserve(
        self: &Rc<Self>,
        p: &ModeratorProfile,
        who: &str,
        mut records: Vec<Value>,
        reservation: Value,
    ) -> Result<WalletRequest> {
        self.ensure_room(p, who, &reservation)?;
        records.push(reservation);
        if let Err(error) = self.save(p, who, &records).await {
            let reserved = records.pop().ok_or("INVALID_HISTORY")?;
            self.cancel_unsent(p, who, &reserved);
            return Err(error);
        }
        Ok(WalletRequest {
            journal: self.clone(),
            profile: p.clone(),
            account: who.into(),
            records,
        })
    }
}

pub(super) fn key(p: &ModeratorProfile, who: &str) -> String {
    format!(
        "swarm-publisher-last-{}-{}-{}-history",
        p.deployment.chain_id,
        p.deployment.moderation.address.to_ascii_lowercase(),
        who.to_ascii_lowercase()
    )
}
#[cfg(not(feature = "isolated-publisher"))]
fn storage() -> Result<web_sys::Storage> {
    web_sys::window()
        .unwrap()
        .local_storage()
        .map_err(|_| "HISTORY_UNAVAILABLE")?
        .ok_or("HISTORY_UNAVAILABLE")
}
pub(super) fn validate(raw: &str, p: &ModeratorProfile, who: &str) -> Result<Vec<Value>> {
    validate_retained(raw, p, who, ledger::ACTIVE_COUNT, ledger::ACTIVE_BYTES)
}
pub(super) fn validate_retained(
    raw: &str,
    p: &ModeratorProfile,
    who: &str,
    max_count: usize,
    max_bytes: usize,
) -> Result<Vec<Value>> {
    if raw.len() > max_bytes {
        return Err("HISTORY_SIZE_LIMIT");
    }
    let records: Vec<Value> = serde_json::from_str(raw).map_err(|_| "INVALID_HISTORY")?;
    if records.len() > max_count {
        return Err("HISTORY_SIZE_LIMIT");
    }
    for r in &records {
        let object = r.as_object().ok_or("INVALID_HISTORY")?;
        if object.keys().any(|k| {
            ![
                "chainId",
                "contract",
                "publisher",
                "action",
                "to",
                "data",
                "intent",
                "caseId",
                "state",
                "hash",
                "requestId",
                "nonce",
                "anchor",
                "resolution",
                "candidateHash",
                "importedDecline",
                "declineAcknowledged",
                "caseEvidence",
                "caseHint",
            ]
            .contains(&k.as_str())
        }) {
            return Err("INVALID_HISTORY");
        }
        if r["chainId"] != p.deployment.chain_id
            || r["contract"] != p.deployment.moderation.address
            || r["publisher"] != who
            || !["approve", "submit", "remove", "refund"]
                .contains(&r["action"].as_str().unwrap_or(""))
            || ![
                "requesting",
                "unknown",
                "unchecked",
                "confirmed",
                "failed",
                "rejected",
                "cancelled",
            ]
            .contains(&r["state"].as_str().unwrap_or(""))
        {
            return Err("INVALID_HISTORY_CONTEXT");
        }
        if r["hash"].is_null()
            && (r.get("requestId").is_none()
                || ["confirmed", "failed", "unchecked"]
                    .contains(&r["state"].as_str().unwrap_or("")))
        {
            return Err("INVALID_HISTORY");
        }
        if !r["hash"].is_null() {
            let h = Uint256::hex(r["hash"].as_str().ok_or("INVALID_HISTORY")?)
                .map_err(|_| "INVALID_HISTORY")?;
            if h == Uint256::ZERO {
                return Err("INVALID_HISTORY");
            }
        }
        if submission(r) {
            let intent = r["intent"].as_object().ok_or("INVALID_HISTORY")?;
            let allowed = if r["action"] == "remove" {
                &[
                    "contentHash",
                    "metaHash",
                    "topics",
                    "fee",
                    "targetModeration",
                    "targetCaseId",
                ][..]
            } else {
                &["contentHash", "metaHash", "topics", "fee"][..]
            };
            if intent.len() != allowed.len()
                || intent.keys().any(|k| !allowed.contains(&k.as_str()))
            {
                return Err("INVALID_HISTORY");
            }
            for field in ["contentHash", "metaHash"] {
                let hash = Uint256::hex(r["intent"][field].as_str().ok_or("INVALID_HISTORY")?)
                    .map_err(|_| "INVALID_HISTORY")?;
                if r["action"] == "submit" && hash == Uint256::ZERO {
                    return Err("INVALID_HISTORY");
                }
            }
            let topics = r["intent"]["topics"].as_array().ok_or("INVALID_HISTORY")?;
            if !(1..=5).contains(&topics.len()) {
                return Err("INVALID_HISTORY");
            }
            for topic in topics {
                Uint256::hex(topic.as_str().ok_or("INVALID_HISTORY")?)
                    .map_err(|_| "INVALID_HISTORY")?;
            }
            fee(r["intent"]["fee"].as_str().ok_or("INVALID_HISTORY")?)
                .map_err(|_| "INVALID_HISTORY")?;
        } else if !r["intent"].is_null() {
            return Err("INVALID_HISTORY");
        }
        let data = r["data"].as_str().ok_or("INVALID_HISTORY")?;
        if data.len() < 10
            || data.len() > 4096
            || data.len() % 2 != 0
            || !data.starts_with("0x")
            || !data[2..].bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err("INVALID_HISTORY");
        }
        if let Some(id) = r.get("requestId") {
            let id = id.as_str().ok_or("INVALID_HISTORY")?;
            if id.is_empty()
                || id.len() > 128
                || !id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-.:".contains(&b))
            {
                return Err("INVALID_HISTORY");
            }
        }
        let expected = match r["action"].as_str().ok_or("INVALID_HISTORY")? {
            "approve" => {
                if data.len() != 138 {
                    return Err("INVALID_HISTORY");
                }
                let amount = Uint256::hex(&format!("0x{}", &data[74..138]))
                    .map_err(|_| "INVALID_HISTORY")?;
                encode_approve(&p.deployment.moderation.address, amount)
                    .map_err(|_| "INVALID_HISTORY")?
            }
            "submit" => {
                let intent = &r["intent"];
                let topics = intent["topics"]
                    .as_array()
                    .ok_or("INVALID_HISTORY")?
                    .iter()
                    .map(|v| v.as_str().map(str::to_owned).ok_or("INVALID_HISTORY"))
                    .collect::<Result<Vec<_>>>()?;
                swarm_core::publisher::encode_submission_parts(
                    intent["contentHash"].as_str().ok_or("INVALID_HISTORY")?,
                    intent["metaHash"].as_str().ok_or("INVALID_HISTORY")?,
                    &topics,
                    fee(intent["fee"].as_str().ok_or("INVALID_HISTORY")?)
                        .map_err(|_| "INVALID_HISTORY")?,
                )
                .map_err(|_| "INVALID_HISTORY")?
            }
            "remove" => {
                let i = &r["intent"];
                // Copy the on-chain target exactly, even if its metadata is unusable.
                // LIST authoring restrictions must not prevent removing a bad approval.
                for topic in i["topics"].as_array().ok_or("INVALID_HISTORY")? {
                    if Uint256::hex(as_str(topic)?).map_err(|e| e.0)? == Uint256::ZERO {
                        return Err("INVALID_HISTORY");
                    }
                }
                let amount = fee(as_str(&i["fee"])?).map_err(|e| e.0)?;
                swarm_core::publisher::encode_removal(
                    as_str(&i["targetModeration"])?,
                    positive(as_str(&i["targetCaseId"])?)?,
                    amount,
                )
                .map_err(|e| e.0)?
            }
            "refund" => {
                let id = positive(r["caseId"].as_str().ok_or("INVALID_HISTORY")?)?;
                format!(
                    "{}{}",
                    swarm_core::selector("withdrawRefund(uint256)"),
                    id.abi()
                )
            }
            _ => return Err("INVALID_HISTORY"),
        };
        if !data.eq_ignore_ascii_case(&expected) {
            return Err("HISTORY_ACTION_MISMATCH");
        }
        let target = if r["action"] == "approve" {
            &p.deployment.token.address
        } else {
            &p.deployment.moderation.address
        };
        if !same_hex_bytes(&r["to"], &json!(target), Some(20)) {
            return Err("INVALID_HISTORY");
        }
        recovery::validate_fields(r)?;
        publications::validate(r)?;
    }
    Ok(records)
}
/// Merge record identity without deleting uncertain broadcasts or promoting imported status.
/// The later slice contains explicit local receipt updates and therefore wins for the same request.
pub(super) fn merge(base: &[Value], updates: &[Value]) -> Result<Vec<Value>> {
    let result = merge_retaining(base, updates)?;
    if result.len() > ledger::TOTAL_COUNT
        || serde_json::to_vec(&result)
            .map_err(|_| "INVALID_HISTORY")?
            .len()
            > ledger::TOTAL_BYTES
    {
        return Err("HISTORY_STORAGE_CAPACITY");
    }
    Ok(result)
}
// Capacity failure must never erase a hash already returned by the wallet.
fn merge_retaining(base: &[Value], updates: &[Value]) -> Result<Vec<Value>> {
    let mut result = Vec::<Value>::new();
    for update in base.iter().chain(updates.iter()) {
        let index = result.iter().position(|old| {
            (!update["requestId"].is_null() && old["requestId"] == update["requestId"])
                || (!update["hash"].is_null() && old["hash"] == update["hash"])
        });
        if let Some(index) = index {
            let old = &result[index];
            if !old["requestId"].is_null()
                && !update["requestId"].is_null()
                && old["requestId"] != update["requestId"]
            {
                return Err("HISTORY_CONFLICT");
            }
            if [
                "chainId",
                "contract",
                "publisher",
                "action",
                "to",
                "data",
                "intent",
                "caseId",
            ]
            .iter()
            .any(|k| old[k] != update[k])
                || (!old["hash"].is_null()
                    && !update["hash"].is_null()
                    && old["hash"] != update["hash"])
            {
                return Err("HISTORY_CONFLICT");
            }
            let mut next = update.clone();
            for field in ["nonce", "anchor"] {
                if !old[field].is_null() && !next[field].is_null() && old[field] != next[field] {
                    return Err("HISTORY_CONFLICT");
                }
                if next[field].is_null() && !old[field].is_null() {
                    next[field] = old[field].clone();
                }
            }
            if next["resolution"].is_null() && !old["resolution"].is_null() {
                next["resolution"] = old["resolution"].clone();
                next["state"] = old["state"].clone();
            }
            if next["caseEvidence"].is_null()
                && !old["caseEvidence"].is_null()
                && !["failed", "cancelled", "rejected"]
                    .contains(&next["state"].as_str().unwrap_or(""))
            {
                next["caseEvidence"] = old["caseEvidence"].clone();
            }
            if next["hash"].is_null() && !old["hash"].is_null() {
                next["hash"] = old["hash"].clone();
                next["state"] = old["state"].clone();
            }
            result[index] = next;
        } else {
            result.push(update.clone());
        }
    }
    Ok(result)
}
fn disk(p: &ModeratorProfile, who: &str) -> Result<ledger::Ledger> {
    #[cfg(feature = "isolated-publisher")]
    let raw = isolated::read(&key(p, who))
        .map_err(|_| "HISTORY_UNAVAILABLE")?
        .unwrap_or_else(|| "[]".into());
    #[cfg(not(feature = "isolated-publisher"))]
    let raw = storage()?
        .get_item(&key(p, who))
        .map_err(|_| "HISTORY_UNAVAILABLE")?
        .unwrap_or_else(|| "[]".into());
    ledger::Ledger::parse(&raw, p, who)
}
impl Journal {
    pub fn load_store(&self, p: &ModeratorProfile, who: &str) -> Result<ledger::Ledger> {
        let mut store = disk(p, who)?;
        // Clean tab caches are snapshots, never instructions to overwrite newer disk state.
        let k = key(p, who);
        let entries = self.entries.borrow();
        if let Some(entry) = entries.get(&k).filter(|entry| entry.fault) {
            if let Some(cached) = &entry.cached {
                store.records = merge_cache(&store.records, &entry.base, cached)?;
                store.reconcile();
            }
        }
        Ok(store)
    }
    pub fn load_current(&self, p: &ModeratorProfile, who: &str) -> Result<Vec<Value>> {
        self.current_from(p, who, &self.load_store(p, who))
    }
    fn current_from(
        &self,
        p: &ModeratorProfile,
        who: &str,
        result: &Result<ledger::Ledger>,
    ) -> Result<Vec<Value>> {
        let mut entry = self.entry(&key(p, who));
        match result {
            Ok(store) => {
                if !entry.fault {
                    entry.base = store.records.clone();
                }
                Ok(store.records.clone())
            }
            Err(error) => {
                entry.fault = true;
                entry.cached.clone().ok_or(*error)
            }
        }
    }
}
// Three-way merge: unchanged cached rows cannot overwrite a newer tab's work.
fn merge_cache(disk: &[Value], base: &[Value], cached: &[Value]) -> Result<Vec<Value>> {
    let mut updates = Vec::new();
    for r in cached {
        let id = recovery::identity(r);
        let original = base.iter().find(|old| recovery::identity(old) == id);
        if original == Some(r) && disk.iter().any(|old| recovery::identity(old) == id) {
            continue;
        }
        if let Some(current) = disk.iter().find(|old| recovery::identity(old) == id) {
            if original != Some(current) && current != r {
                if resolved(current)
                    && !resolved(r)
                    && same_hex_bytes(&current["hash"], &r["hash"], Some(32))
                {
                    continue;
                }
                if resolved(current) && resolved(r) && current["state"] != r["state"] {
                    return Err("HISTORY_CONCURRENT_CHANGE");
                }
                if !current["resolution"].is_null()
                    && !r["resolution"].is_null()
                    && current["resolution"] != r["resolution"]
                {
                    return Err("HISTORY_CONCURRENT_CHANGE");
                }
                if !current["caseEvidence"].is_null()
                    && !r["caseEvidence"].is_null()
                    && current["caseEvidence"] != r["caseEvidence"]
                {
                    return Err("HISTORY_CONCURRENT_CHANGE");
                }
            }
        }
        updates.push(r.clone());
    }
    merge_retaining(disk, &updates)
}
impl Journal {
    fn stage(&self, k: &str, records: Vec<Value>) {
        let mut entry = self.entry(k);
        entry.cached = Some(records);
        entry.fault = true;
    }
    pub async fn persist(
        &self,
        p: &ModeratorProfile,
        who: &str,
        mut store: ledger::Ledger,
    ) -> Result<()> {
        if !self.write_lock.get() {
            return Err("HISTORY_COORDINATION_UNAVAILABLE");
        }
        let k = key(p, who);
        self.stage(&k, store.records.clone());
        store.reconcile();
        store.revision = store
            .revision
            .checked_add(1)
            .ok_or("HISTORY_REVISION_LIMIT")?;
        let raw = store.encode(p, who)?;
        #[cfg(feature = "isolated-publisher")]
        isolated::save(&k, &raw)
            .await
            .map_err(|_| "HISTORY_SAVE_FAILED")?;
        #[cfg(not(feature = "isolated-publisher"))]
        storage()?
            .set_item(&k, &raw)
            .map_err(|_| "HISTORY_SAVE_FAILED")?;
        let mut entry = self.entry(&k);
        entry.base = store.records;
        entry.fault = false;
        Ok(())
    }
    pub async fn save(&self, p: &ModeratorProfile, who: &str, records: &[Value]) -> Result<()> {
        let k = key(p, who);
        let cached = self
            .entries
            .borrow()
            .get(&k)
            .filter(|entry| entry.fault)
            .and_then(|entry| entry.cached.clone())
            .unwrap_or_default();
        let incoming = merge_retaining(&cached, records)?;
        // Stage before bounds, parsing, quota or disk failures. Export sees all known hashes.
        self.stage(&k, incoming.clone());
        let mut store = disk(p, who)?;
        let base = self.entry(&k).base.clone();
        store.records = merge_cache(&store.records, &base, &incoming)?;
        self.persist(p, who, store).await
    }
}
fn rebase_checked(base: &mut Vec<Value>, disk: &[Value], id: &str) {
    base.retain(|r| recovery::identity(r) != id);
    if let Some(r) = disk.iter().find(|r| recovery::identity(r) == id) {
        base.push(r.clone());
    }
}
// Only the canonical receipt checker calls this after its final context checks.
// Rebase that one checked identity; unrelated dirty rows still undergo conflict checks.
impl Journal {
    pub async fn save_checked(
        &self,
        p: &ModeratorProfile,
        who: &str,
        records: &[Value],
        checked: &Value,
    ) -> Result<()> {
        if !self.write_lock.get() {
            return Err("HISTORY_COORDINATION_UNAVAILABLE");
        }
        let k = key(p, who);
        let cached = self.entry(&k).cached.clone().unwrap_or_default();
        self.stage(&k, merge_retaining(&cached, records)?);
        let current = disk(p, who)?;
        rebase_checked(
            &mut self.entry(&k).base,
            &current.records,
            &recovery::identity(checked),
        );
        self.save(p, who, records).await
    }
    pub fn ensure_room(&self, p: &ModeratorProfile, who: &str, reservation: &Value) -> Result<()> {
        self.load_store(p, who)?.room(reservation)
    }
    pub fn import_room(&self, p: &ModeratorProfile, who: &str, records: &[Value]) -> Result<()> {
        let mut store = self.load_store(p, who)?;
        let previous = store.active();
        let before_count = previous.len();
        let before_bytes = serde_json::to_vec(&previous)
            .map_err(|_| "INVALID_HISTORY")?
            .len();
        store.records = records.to_vec();
        store.reconcile();
        let active = store.active();
        let after_bytes = serde_json::to_vec(&active)
            .map_err(|_| "INVALID_HISTORY")?
            .len();
        if (active.len() > ledger::ACTIVE_COUNT && active.len() > before_count)
            || (after_bytes > ledger::ACTIVE_BYTES && after_bytes > before_bytes)
        {
            return Err("HISTORY_IMPORT_CAPACITY");
        }
        Ok(())
    }
    /// Called only when persistence failed before opening a wallet prompt.
    pub fn cancel_unsent(&self, p: &ModeratorProfile, who: &str, reservation: &Value) {
        if let Some(records) = self.entry(&key(p, who)).cached.as_mut() {
            records.retain(|r| r["requestId"] != reservation["requestId"] || !r["hash"].is_null());
        }
    }
}
fn guard_state(records: &[Value], action: &str, intent: &Value, caseid: &str) -> Result<bool> {
    let mut repeated = false;
    for r in records {
        let matching = match action {
            "approve" => r["action"] == "approve",
            "submit" => {
                r["action"] == "approve"
                    || (r["action"] == "submit"
                        && r["intent"]["contentHash"] == intent["contentHash"]
                        && r["intent"]["metaHash"] == intent["metaHash"]
                        && r["intent"]["topics"] == intent["topics"])
            }
            "remove" => {
                r["action"] == "approve"
                    || r["action"] == "remove"
                        && same_hex_bytes(
                            &r["intent"]["targetModeration"],
                            &intent["targetModeration"],
                            Some(20),
                        )
                        && r["intent"]["targetCaseId"] == intent["targetCaseId"]
            }
            "refund" => r["action"] == "refund" && r["caseId"] == caseid,
            _ => false,
        };
        if matching && blocks_payment(r) {
            return Err("CHECK_PRIOR_TRANSACTION_BEFORE_RESENDING");
        }
        repeated |= matching
            && r["state"] == "confirmed"
            && r["action"] == action
            && ["submit", "remove"].contains(&action);
    }
    Ok(repeated)
}
fn related_submissions(records: &[Value], action: &str) -> Vec<Value> {
    if !["submit", "remove"].contains(&action) {
        return vec![];
    }
    records
        .iter()
        .filter(|r| r["action"] == action)
        .cloned()
        .collect()
}
pub(super) async fn guard_family(
    a: &Rc<RefCell<App>>,
    p: &ModeratorProfile,
    who: &str,
    records: &[Value],
    action: &str,
    intent: &Value,
    caseid: &str,
) -> Result<()> {
    confirm_resubmission(
        guard_family_state(a, p, who, records, action, intent, caseid)?,
        action,
    )
    .await
}
pub(super) fn guard_family_state(
    a: &Rc<RefCell<App>>,
    p: &ModeratorProfile,
    who: &str,
    records: &[Value],
    action: &str,
    intent: &Value,
    caseid: &str,
) -> Result<bool> {
    if !["submit", "remove"].contains(&action) {
        return guard_state(records, action, intent, caseid);
    }
    let mut all = records.to_vec();
    if let Some(family) = &p.deployment.persistent {
        for version in &family.versions {
            if version
                .moderation
                .address
                .eq_ignore_ascii_case(&p.deployment.moderation.address)
            {
                continue;
            }
            let origin =
                swarm_core::versioning::select(p, &version.moderation.address).map_err(|e| e.0)?;
            let related = related_submissions(&journal(a).load_current(&origin, who)?, action);
            guard_state(&related, action, intent, caseid)
                .map_err(|_| "OTHER_VERSION_REQUEST_UNRESOLVED")?;
            all.extend(related);
        }
    }
    guard_state(&all, action, intent, caseid)
}
async fn confirm_resubmission(repeated: bool, action: &str) -> Result<()> {
    if !repeated {
        return Ok(());
    }
    let message = if action == "remove" {
        "Removal of this approval was already submitted. Request another review and pay again?"
    } else {
        "This publication was already submitted. Start another review and pay the fee again?"
    };
    #[cfg(feature = "isolated-publisher")]
    let accepted = isolated::confirm_repeat(message)
        .await
        .map_err(|_| "CONFIRMATION_FAILED")?
        .as_bool()
        == Some(true);
    #[cfg(not(feature = "isolated-publisher"))]
    let accepted = web_sys::window()
        .unwrap()
        .confirm_with_message(message)
        .map_err(|_| "CONFIRMATION_FAILED")?;
    if !accepted {
        return Err("RESUBMISSION_CANCELLED");
    }
    Ok(())
}
pub(super) fn record(
    p: &ModeratorProfile,
    who: &str,
    action: &str,
    to: &str,
    data: &str,
    intent: Value,
    caseid: String,
) -> Value {
    json!({"chainId":p.deployment.chain_id,"contract":p.deployment.moderation.address,"publisher":who,"action":action,"to":to,"data":data,"intent":intent,"caseId":caseid,"state":"requesting","hash":null,"requestId":format!("{}-{}",js_sys::Date::now(),js_sys::Math::random())})
}

/// Ethereum hex is an encoding of bytes: letter case is not part of identity.
/// Require well-formed, equally sized fields before accepting a case variant.
pub(super) fn same_hex_bytes(left: &Value, right: &Value, size: Option<usize>) -> bool {
    let (Some(left), Some(right)) = (left.as_str(), right.as_str()) else {
        return false;
    };
    let (Some(a), Some(b)) = (left.strip_prefix("0x"), right.strip_prefix("0x")) else {
        return false;
    };
    if a.len() != b.len() || a.len() % 2 != 0 || left.len() > 4096 {
        return false;
    }
    if match size {
        Some(bytes) => a.len() != bytes * 2,
        None => a.len() < 8,
    } {
        return false;
    }
    a.bytes().all(|v| v.is_ascii_hexdigit())
        && b.bytes().all(|v| v.is_ascii_hexdigit())
        && a.eq_ignore_ascii_case(b)
}
/// Resolve only one journal request. An already known hash never clears a different unknown request.
pub(super) fn receipt_record_index(
    records: &[Value],
    hash: &str,
    to: &Value,
    data: &Value,
) -> Result<Option<usize>> {
    let hash_value = json!(hash);
    let known = records
        .iter()
        .enumerate()
        .filter(|(_, r)| same_hex_bytes(&r["hash"], &hash_value, Some(32)))
        .map(|(i, _)| i)
        .collect::<Vec<_>>();
    let candidates = if known.is_empty() {
        records
            .iter()
            .enumerate()
            .filter(|(_, r)| {
                uncertain_without_hash(r)
                    && same_hex_bytes(&r["to"], to, Some(20))
                    && same_hex_bytes(&r["data"], data, None)
            })
            .map(|(i, _)| i)
            .collect::<Vec<_>>()
    } else {
        known
    };
    if candidates.len() > 1 {
        return Err("HISTORY_AMBIGUOUS_TRANSACTION");
    }
    if let Some(&i) = candidates.first() {
        if !same_hex_bytes(&records[i]["to"], to, Some(20))
            || !same_hex_bytes(&records[i]["data"], data, None)
        {
            return Err("HISTORY_TRANSACTION_MISMATCH");
        }
        Ok(Some(i))
    } else {
        Ok(None)
    }
}

// Serialize all journal writers across tabs. A busy lock refuses instead of queuing a send.
// The isolated provider reloads the account's saved rows when granting
// the history lease. Never save or prompt from this read-only operation.
pub(super) async fn refresh_current(a: &Rc<RefCell<App>>) -> Result<()> {
    #[cfg(feature = "isolated-publisher")]
    return with_lock(a, |state| async move {
        let (p, who, _) = context(&state)?;
        journal(&state).load_current(&p, &who).map(|_| ())
    })
    .await;
    #[cfg(not(feature = "isolated-publisher"))]
    {
        let (p, who, _) = context(a)?;
        journal(a).load_current(&p, &who).map(|_| ())
    }
}

pub(super) async fn coordinated(a: &Rc<RefCell<App>>, action: Action) -> ActionResult {
    if !action.writes_history() {
        return run(a, action).await;
    }
    with_lock(a, move |state| async move { run(&state, action).await }).await
}

pub(super) async fn with_lock<
    T: 'static,
    E: From<&'static str> + 'static,
    F: std::future::Future<Output = std::result::Result<T, E>> + 'static,
>(
    a: &Rc<RefCell<App>>,
    operation: impl Fn(Rc<RefCell<App>>) -> F + 'static,
) -> std::result::Result<T, E> {
    let epoch = a.borrow().epoch;
    let state = a.clone();
    crate::browser::coordination::run_if_available(
        "swarm-publisher-history-v2",
        crate::browser::coordination::Errors {
            unavailable: "HISTORY_COORDINATION_UNAVAILABLE",
            busy: "HISTORY_BUSY_IN_ANOTHER_TAB",
            failed: "HISTORY_COORDINATION_FAILED",
        },
        move || {
            let state = state.clone();
            let future = operation(state.clone());
            async move {
                active(&state, epoch)?;
                journal(&state).write_lock.set(true);
                let result = future.await;
                journal(&state).write_lock.set(false);
                result
            }
        },
    )
    .await?
}
