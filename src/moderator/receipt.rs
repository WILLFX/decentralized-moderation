//! Volatile receipt observations. Only the authenticated journal can release a send.
use crate::moderator::requests::Request;

const FIRST_MS: f64 = 15_000.0;
const MAX_MS: f64 = 120_000.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Check {
    Pending,
    Mined,
    Final,
    Deferred,
    Journal,
    Failed,
    Mismatch,
}

impl Check {
    pub fn error(code: &str) -> Self {
        match code {
            "REQUEST_WAIT_FINALITY" => Self::Mined,
            "REQUEST_BUSY_IN_ANOTHER_TAB" | "CONTEXT_CHANGED" | "CHECK_DEFERRED" => Self::Deferred,
            "REQUEST_STORAGE_FAILED"
            | "REQUEST_HISTORY_INVALID"
            | "REQUEST_HISTORY_CONFLICT"
            | "REQUEST_COORDINATION_UNAVAILABLE"
            | "REQUEST_COORDINATION_FAILED" => Self::Journal,
            "REQUEST_TRANSACTION_MISMATCH" | "INVALID_TRANSACTION_HASH" => Self::Mismatch,
            _ => Self::Failed,
        }
    }
}

pub(super) struct FollowUp {
    pub request: Request,
    pub candidate: String,
    served: f64,
    last_attempt: f64,
    delay: f64,
    mined: bool,
    pub running: bool,
    pub note: String,
}

impl FollowUp {
    pub fn new(request: &Request, candidate: &str) -> Self {
        Self {
            request: request.clone(),
            candidate: candidate.to_owned(),
            served: 0.0,
            last_attempt: 0.0,
            delay: 0.0,
            mined: false,
            running: false,
            note: String::new(),
        }
    }

    pub fn matches(&self, row: &Request, hash: &str) -> bool {
        self.request.same_submission(row) && self.candidate.eq_ignore_ascii_case(hash)
    }

    pub fn due(&self, urgent: bool) -> f64 {
        self.last_attempt
            + if urgent {
                self.delay.min(FIRST_MS)
            } else {
                self.delay
            }
    }

    // Queue position and RPC backoff are separate. Even an interrupted
    // attempt yields to other ready requests, including on journal failure.
    pub fn priority(job: Option<&Self>, urgent: bool, now: f64) -> (bool, u64) {
        let ready = job.map_or(0.0, |f| f.due(urgent).max(f.served));
        (!(urgent || now >= ready + MAX_MS), ready as u64)
    }

    pub fn start(&mut self) -> bool {
        if self.running {
            return false;
        }
        self.running = true;
        self.note = if self.mined {
            "Previously mined. Checking finality…"
        } else {
            "Checking the saved transaction…"
        }
        .into();
        true
    }

    // Defer without advancing the retry clock when no receipt read ran.
    pub fn finish(&mut self, result: Check, now: f64) {
        self.running = false;
        self.served = now;
        if matches!(result, Check::Pending | Check::Mined | Check::Failed) {
            self.last_attempt = now;
            self.delay = (self.delay * 2.0).clamp(FIRST_MS, MAX_MS);
        }
        let was_mined = self.mined;
        self.mined |= result == Check::Mined;
        let note=match result {
            Check::Mined=>"Mined. Waiting for final confirmation.",
            Check::Pending if was_mined=>"The receipt is no longer visible. Checking again.",
            Check::Pending if !self.request.hash.as_ref().is_some_and(|h|h.eq_ignore_ascii_case(&self.candidate))=>"No receipt for the supplied hash yet. The original request is still unresolved.",
            Check::Pending=>"Submitted. Waiting for a receipt.",
            Check::Deferred=>"Check interrupted or busy in another tab. Will retry when available.",
            Check::Journal=>"Saved requests unavailable. Retry the journal check.",
            Check::Mismatch=>"This hash does not match the saved request. Check wallet activity.",
            Check::Failed=>"Receipt check failed. The transaction outcome is still unknown. Retrying automatically.",
            Check::Final=>"Final receipt verified.",
        };
        self.note = if was_mined && !matches!(result, Check::Final | Check::Mined) {
            format!("Last verified as mined, not final. {note}")
        } else {
            note.into()
        };
    }
}
