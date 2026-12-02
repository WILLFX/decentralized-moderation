//! One atomic local snapshot: active requests and retained, file-backed history.
use super::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
pub(super) const ACTIVE_COUNT: usize = 100;
pub(super) const ACTIVE_BYTES: usize = 256 * 1024;
pub(super) const TOTAL_COUNT: usize = 2000;
pub(super) const TOTAL_BYTES: usize = 4 * 1024 * 1024;
pub(super) const FILE_BYTES: usize = 1024 * 1024;
pub(super) const PAGE: usize = 10;
const UPDATE_RESERVE: usize = 2048;
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Ledger {
    pub version: u8,
    pub revision: u64,
    pub records: Vec<Value>,
    pub archived: BTreeMap<String, String>,
}
impl Default for Ledger {
    fn default() -> Self {
        Self {
            version: 2,
            revision: 0,
            records: vec![],
            archived: BTreeMap::new(),
        }
    }
}
pub(super) fn fingerprint(r: &Value) -> String {
    swarm_core::keccak256_hex(serde_json::to_string(r).unwrap().as_bytes())
}
impl Ledger {
    pub fn parse(raw: &str, p: &ModeratorProfile, who: &str) -> Result<Self> {
        if raw.trim_start().starts_with('[') {
            return Ok(Self {
                records: history::validate(raw, p, who)?,
                ..Self::default()
            });
        }
        if raw.len() > TOTAL_BYTES {
            return Err("HISTORY_STORAGE_CAPACITY");
        }
        let store: Self = serde_json::from_str(raw).map_err(|_| "INVALID_HISTORY")?;
        store.validate(p, who)?;
        Ok(store)
    }
    pub fn validate(&self, p: &ModeratorProfile, who: &str) -> Result<()> {
        if self.version != 2
            || self.records.len() > TOTAL_COUNT
            || self.archived.len() > TOTAL_COUNT
        {
            return Err("INVALID_HISTORY");
        }
        history::validate_retained(
            &serde_json::to_string(&self.records).map_err(|_| "INVALID_HISTORY")?,
            p,
            who,
            TOTAL_COUNT,
            TOTAL_BYTES,
        )?;
        if history::merge(&[], &self.records)?.len() != self.records.len() {
            return Err("HISTORY_CONFLICT");
        }
        for (id, hash) in &self.archived {
            let r = self
                .records
                .iter()
                .find(|r| recovery::identity(r) == *id)
                .ok_or("INVALID_HISTORY_ARCHIVE")?;
            if !history::resolved(r) || fingerprint(r) != *hash {
                return Err("INVALID_HISTORY_ARCHIVE");
            }
        }
        Ok(())
    }
    pub fn encode(&self, p: &ModeratorProfile, who: &str) -> Result<String> {
        self.validate(p, who)?;
        let raw = serde_json::to_string(self).map_err(|_| "INVALID_HISTORY")?;
        if raw.len() > TOTAL_BYTES {
            return Err("HISTORY_STORAGE_CAPACITY");
        }
        Ok(raw)
    }
    pub fn is_archived(&self, r: &Value) -> bool {
        self.archived.contains_key(&recovery::identity(r))
    }
    pub fn active(&self) -> Vec<Value> {
        self.records
            .iter()
            .filter(|r| !self.is_archived(r))
            .cloned()
            .collect()
    }
    pub fn eligible(&self) -> Vec<Value> {
        self.records
            .iter()
            .filter(|r| history::resolved(r) && !self.is_archived(r))
            .cloned()
            .collect()
    }
    // A fresh receipt that changes an archived record requires a new verified backup.
    pub fn reconcile(&mut self) {
        self.archived.retain(|id, hash| {
            self.records.iter().any(|r| {
                recovery::identity(r) == *id && history::resolved(r) && fingerprint(r) == *hash
            })
        });
    }
    pub fn room(&self, extra: &Value) -> Result<()> {
        let active = self.active();
        let unsettled = active.iter().filter(|r| !history::resolved(r)).count();
        let growth = (unsettled + 1) * UPDATE_RESERVE;
        let extra = serde_json::to_vec(extra)
            .map_err(|_| "INVALID_HISTORY")?
            .len()
            + 1;
        let active_bytes = serde_json::to_vec(&active)
            .map_err(|_| "INVALID_HISTORY")?
            .len();
        if active.len() >= ACTIVE_COUNT || active_bytes + extra + growth > ACTIVE_BYTES {
            return Err("HISTORY_ACTIVE_CAPACITY");
        }
        let total = serde_json::to_vec(self)
            .map_err(|_| "INVALID_HISTORY")?
            .len();
        if self.records.len() >= TOTAL_COUNT || total + extra + growth > TOTAL_BYTES {
            return Err("HISTORY_STORAGE_CAPACITY");
        }
        Ok(())
    }
    pub fn archive(&mut self, expected: &[Value]) -> Result<()> {
        if expected.is_empty() {
            return Err("NOTHING_TO_ARCHIVE");
        }
        // Validate the whole snapshot before changing any archive marker.
        for old in expected {
            let id = recovery::identity(old);
            let current = self
                .records
                .iter()
                .find(|r| recovery::identity(r) == id)
                .ok_or("ARCHIVE_SNAPSHOT_CHANGED")?;
            if current != old || !history::resolved(current) || self.is_archived(current) {
                return Err("ARCHIVE_SNAPSHOT_CHANGED");
            }
        }
        for r in expected {
            self.archived.insert(recovery::identity(r), fingerprint(r));
        }
        Ok(())
    }
}
