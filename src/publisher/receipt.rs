//! Transient presentation only. Only validated journal evidence can supply a case.
use super::{history, recovery};
use serde_json::Value;

pub(super) fn case_id(record: &Value) -> Option<&str> {
    if record["state"] != "confirmed" {
        return None;
    }
    // Existing journal validation checks block and case fields. Imported hints
    // and legacy rows without a matched transaction are not case evidence.
    let hash = record["caseEvidence"]["transactionHash"].as_str()?;
    if ![
        record["hash"].as_str(),
        record["resolution"]["hash"].as_str(),
    ]
    .into_iter()
    .flatten()
    .any(|known| known.eq_ignore_ascii_case(hash))
    {
        return None;
    }
    record["caseEvidence"]["caseId"].as_str()
}

// A fallback is a hash to check, never evidence of a case.
pub(super) fn submission_hash(record: &Value) -> Option<&str> {
    if case_id(record).is_some() {
        record["caseEvidence"]["transactionHash"].as_str()
    } else {
        history::recovery_hash(record)
    }
}

pub(super) fn followup_message(verified: bool, submission: bool) -> String {
    let subject = if verified {
        "verified case"
    } else {
        "recorded submission"
    };
    let pending = if submission {
        "Another submission"
    } else {
        "A separate spending approval"
    };
    format!("{pending} needs checking. The {subject} above is unchanged.")
}

// Case numbers increase within one deployment. Import position, wallet time
// and hints do not establish an order between confirmed cases.
pub(super) fn confirmation<'a>(matching: impl Iterator<Item = &'a Value>) -> Option<&'a Value> {
    matching
        .filter(|row| row["state"] == "confirmed")
        .max_by_key(|row| {
            let number = case_id(row).unwrap_or("").trim_start_matches('0');
            (number.len(), number)
        })
}

pub(super) fn switch_message(id: Option<&str>) -> String {
    let name = id
        .map(|n| format!("Case {n}"))
        .unwrap_or_else(|| "This submission".into());
    format!("{name} could not open while saved payments are being updated. Try again in a moment. No payment was sent.")
}

// Check both the identity selected before taking the history lock and the
// validated record read under that lock. Imported hints never bind a case.
pub(super) fn require_same_case(
    record: &Value,
    selected: Option<&str>,
    observed: Option<&str>,
) -> Result<(), &'static str> {
    for known in [selected, case_id(record)].into_iter().flatten() {
        if Some(known) != observed {
            return Err("PUBLICATION_RECEIPT_CHANGED");
        }
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Submission<'a> {
    Verified(&'a str),
    Recorded,
    Failed,
    Cancelled,
    Rejected,
    Pending,
}

impl<'a> Submission<'a> {
    pub fn from_record(row: &'a Value) -> Self {
        match row["state"].as_str() {
            Some("confirmed") => case_id(row).map(Self::Verified).unwrap_or(Self::Recorded),
            Some("failed") => Self::Failed,
            Some("cancelled") => Self::Cancelled,
            Some("rejected") => Self::Rejected,
            _ => Self::Pending,
        }
    }

    pub fn explanation(self) -> Option<&'static str> {
        match self {
            Self::Failed => Some("Submission reverted on-chain. This attempt created no case. Network gas may have been spent."),
            Self::Cancelled => Some("Cancellation confirmed on-chain. This attempt created no case. Network gas may have been spent."),
            Self::Rejected => Some("The wallet request was declined or not sent. No case was created by this attempt."),
            _ => None,
        }
    }

    pub fn heading(self, removal: bool, title: Option<&str>) -> String {
        let kind = if removal {
            "Removal request"
        } else {
            "Submission"
        };
        match self {
            Self::Verified(id) if removal => format!("Removal request · Case {id}"),
            Self::Verified(id) => match title.filter(|s| !s.trim().is_empty()) {
                Some(title) => format!("{title} · Case {id}"),
                None => format!("Case {id}"),
            },
            Self::Recorded => format!("{kind} recorded · case number unverified"),
            Self::Failed => format!("{kind} failed"),
            Self::Cancelled => format!("{kind} cancelled"),
            Self::Rejected => format!("{kind} not sent"),
            Self::Pending => format!("{kind} awaiting verification"),
        }
    }

    pub fn action(self) -> Option<String> {
        match self {
            Self::Verified(id) => Some(format!("View case {id}")),
            Self::Recorded => Some("Verify submitted case".into()),
            Self::Pending => Some("Check payment and view case".into()),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Request {
    pub id: String,
    pub hash: String,
    chain: u64,
    contract: String,
    publisher: String,
}

impl Request {
    pub fn pending(row: &Value) -> Option<Self> {
        if row["action"] != "submit" || !history::blocks_payment(row) {
            return None;
        }
        Self::from_row(row)
    }

    fn from_row(row: &Value) -> Option<Self> {
        Some(Self {
            id: recovery::identity(row),
            hash: submission_hash(row)?.to_owned(),
            chain: row["chainId"].as_u64()?,
            contract: row["contract"].as_str()?.to_owned(),
            publisher: row["publisher"].as_str()?.to_owned(),
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Status {
    Checking,
    Busy,
    Pending,
    Unavailable,
    Refused(&'static str),
}

impl Status {
    pub fn from_error(code: &'static str) -> Self {
        match code {
            "HISTORY_BUSY_IN_ANOTHER_TAB" => Self::Busy,
            "SUBMISSION_NOT_VERIFIED" => Self::Pending,
            "TIMEOUT"
            | "RPC_ERROR"
            | "RPC_READ_FAILED"
            | "RPC_HTTP_ERROR"
            | "RESOURCE_READ_FAILED"
            | "RESOURCE_UNAVAILABLE"
            | "HTTP_ERROR" => Self::Unavailable,
            _ => Self::Refused(code),
        }
    }

    pub fn message(self) -> String {
        match self {
            Self::Checking => "Checking your saved payment and case number…",
            Self::Busy => "Another check is updating saved payments. Wait briefly or check again. Do not pay again.",
            Self::Pending => "Receipt pending or unavailable. Check again without sending another payment.",
            Self::Unavailable => "Couldn’t reach the network to verify payment. Your request is saved. Retry the check.",
            Self::Refused(code) => return super::presentation::error(code),
        }.into()
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Historical {
    Unavailable,
    Conflict,
}
impl Historical {
    pub fn message(self) -> &'static str {
        match self {
            Self::Unavailable => "Previously verified. The latest receipt check could not confirm this case. Check again without paying.",
            Self::Conflict => "The receipt conflicts with the saved case. The earlier case number is kept for recovery. Do not pay again.",
        }
    }
}

#[derive(Default)]
pub(super) struct Checks {
    // A retry temporarily shows Checking. Only saved evidence retires its warning.
    active: Option<(u64, Request)>,
    problems: Vec<(Request, Status)>,
    // A saved confirmation still guards against resending. Only a fresh
    // matching receipt can clear a later failed recheck of that case.
    historical: std::collections::BTreeMap<(Request, String), Historical>,
}

impl Checks {
    pub fn historical(&self, row: &Value) -> Option<Historical> {
        if self.historical.is_empty() {
            return None;
        }
        self.historical
            .get(&(Request::from_row(row)?, case_id(row)?.to_owned()))
            .copied()
    }

    pub fn rechecked(
        &mut self,
        row: &Value,
        hash: &str,
        observed: Result<Option<&str>, &'static str>,
    ) {
        let Some(id) = case_id(row) else { return };
        let Some(key) = Request::from_row(row) else {
            return;
        };
        if !key.hash.eq_ignore_ascii_case(hash) {
            return;
        }
        let key = (key, id.to_owned());
        match observed {
            Ok(Some(found)) if found == id => {
                self.historical.remove(&key);
            }
            Err("PUBLICATION_RECEIPT_CHANGED") | Ok(Some(_)) => {
                self.historical.insert(key, Historical::Conflict);
            }
            _ => {
                self.historical
                    .entry(key)
                    .or_insert(Historical::Unavailable);
            }
        }
    }

    pub fn checking(&self) -> bool {
        self.active.is_some()
    }

    pub fn checking_id(&self, id: &str) -> bool {
        self.active.as_ref().is_some_and(|(_, req)| req.id == id)
    }

    pub fn begin(&mut self, epoch: u64, request: &Request) -> bool {
        if self.checking() {
            return false;
        }
        self.active = Some((epoch, request.clone()));
        true
    }

    pub fn finish(&mut self, epoch: u64, request: &Request, status: Option<Status>) -> bool {
        if !self
            .active
            .as_ref()
            .is_some_and(|(started, key)| *started == epoch && key == request)
        {
            return false;
        }
        self.active = None;
        if let Some(status) = status {
            self.note(request, status);
        }
        true
    }

    pub fn note(&mut self, request: &Request, status: Status) {
        self.problems.retain(|(key, _)| key != request);
        self.problems.push((request.clone(), status));
    }

    pub fn reconcile(&mut self, records: &[Value]) {
        self.problems.retain(|(key, _)| {
            !records.iter().any(|row| {
                history::resolved(row)
                    && row["action"] == "submit"
                    && recovery::identity(row) == key.id
                    && [row["hash"].as_str(), history::recovery_hash(row)]
                        .contains(&Some(key.hash.as_str()))
                    && row["chainId"] == key.chain
                    && row["contract"] == key.contract
                    && row["publisher"] == key.publisher
                    && (row["state"] != "confirmed" || case_id(row).is_some())
            })
        });
    }

    pub fn status(&self, row: &Value) -> Option<Status> {
        let key = Request::pending(row)?;
        if self
            .active
            .as_ref()
            .is_some_and(|(_, active)| active == &key)
        {
            return Some(Status::Checking);
        }
        self.problems
            .iter()
            .find(|(k, _)| k == &key)
            .map(|(_, s)| *s)
    }
}
