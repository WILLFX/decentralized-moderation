//! Display state only. Wallet operations always obtain their own evidence.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Status {
    Verified,
    Rechecking,
    Failed,
    Expired,
}

pub(super) struct Duty<T> {
    pub value: Result<T, &'static str>,
    status: Status,
    pub window: Option<Window>,
}

impl<T> Duty<T> {
    pub fn pending_check(&mut self) {
        self.status = Status::Rechecking;
    }

    pub fn needs_check(&self) -> bool {
        self.status != Status::Verified
    }

    pub fn rechecking(&self) -> bool {
        self.status == Status::Rechecking
    }
    pub fn failed(&self) -> bool {
        self.status == Status::Failed
    }

    pub fn status(&self, block_time: u64, now: u64, deadline: Option<u64>) -> Status {
        match self.status {
            Status::Verified => freshness(block_time, now, deadline),
            other => other,
        }
    }
}

impl Status {
    pub fn label(self) -> &'static str {
        match self {
            Self::Verified => "Verified",
            Self::Failed => "Last verified · check failed",
            Self::Rechecking => "Cached · rechecking",
            Self::Expired => "Last verified · update needed",
        }
    }
}

// Use the same 90-second presentation horizon as discovery. This is never
// an authorization check. The device clock cannot open or close a phase.
pub(super) fn freshness(block_time: u64, now: u64, deadline: Option<u64>) -> Status {
    if now.abs_diff(block_time) >= 90 || deadline.is_some_and(|at| at <= now) {
        Status::Expired
    } else {
        Status::Verified
    }
}

// A failed lookup cannot erase a previously authenticated obligation. Never
// let a lagging RPC head replace a newer snapshot for this deployment and case.
pub(super) fn record<K, T>(
    rows: &mut Vec<(K, Duty<T>)>,
    key: K,
    value: Result<T, &'static str>,
    same: impl Fn(&K, &K) -> bool,
    height: impl Fn(&T) -> u64,
) {
    let status = if value.is_ok() {
        Status::Verified
    } else {
        Status::Failed
    };
    if let Some((_, old)) = rows.iter_mut().find(|(k, _)| same(k, &key)) {
        if let Ok(last) = &old.value {
            if value
                .as_ref()
                .map_or(true, |new| height(new) < height(last))
            {
                old.status = Status::Failed;
                return;
            }
        }
        old.value = value;
        old.status = status;
    } else {
        rows.push((
            key,
            Duty {
                value,
                status,
                window: None,
            },
        ));
    }
}

pub(super) fn deadline_text(status: Status, at: &str, remaining: u64) -> String {
    match status {
        Status::Verified if remaining > 0 => {
            format!("Reveal by {at} · ~{} min left", remaining.div_ceil(60))
        }
        Status::Failed => format!("Last verified reveal deadline: {at} · Check failed"),
        Status::Rechecking => format!("Last verified reveal deadline: {at} · Rechecking"),
        _ => format!("Last verified reveal deadline: {at} · Recheck availability"),
    }
}

// Keep the cases when visibility changes, but discard them when account
// ownership changes. In both cases all previously dispatched reads expire.
pub(super) fn interrupt<K, T>(
    rows: &mut Vec<(K, Duty<T>)>,
    epoch: &std::cell::Cell<u64>,
    forget_account: bool,
) {
    epoch.set(epoch.get().wrapping_add(1));
    if forget_account {
        rows.clear();
    } else {
        for (_, row) in rows {
            row.pending_check();
        }
    }
}

pub(super) fn message(
    connected: bool,
    hidden: bool,
    returning: bool,
    checking: bool,
) -> &'static str {
    if !connected {
        return "Vote monitoring is off. Connect the intended account to check its known votes.";
    }
    if hidden {
        return "Monitoring paused while hidden. Deadlines still run.";
    }
    if returning {
        return "Back in view. Rechecking known votes after a pause. Previous times are historical.";
    }
    if checking {
        return "Checking known votes for this account. Other votes may be missing.";
    }
    "Known votes only. Checks pause while hidden and stop on close or account change. Deadlines still run."
}
// Keep retained IDs at stable positions while rescan results come and go.
// The round-robin cursor must refer to the same ring after a partial scan.
pub(super) fn merge_queue<K>(
    ring: &mut Vec<K>,
    found: impl IntoIterator<Item = K>,
    identity: impl Fn(&K) -> String,
) {
    let mut seen = ring
        .iter()
        .map(&identity)
        .collect::<std::collections::BTreeSet<_>>();
    for k in found {
        if seen.insert(identity(&k)) {
            ring.push(k);
        }
    }
}
pub(super) fn next_batch<K: Clone>(
    ring: &[K],
    cursor: &mut usize,
    mut priority: Vec<K>,
    eligible: impl Fn(&K) -> bool,
    identity: impl Fn(&K) -> String,
) -> Vec<K> {
    priority.truncate(4);
    let mut seen = priority
        .iter()
        .map(&identity)
        .collect::<std::collections::BTreeSet<_>>();
    for _ in 0..ring.len() {
        let k = &ring[*cursor % ring.len()];
        *cursor = (*cursor + 1) % ring.len();
        if seen.insert(identity(k)) && eligible(k) {
            priority.push(k.clone());
        }
        if priority.len() == 10 {
            break;
        }
    }
    priority
}

// This is a display-only historical observation, never an input to reveal guards.
#[derive(Clone, Debug)]
pub(super) struct Window {
    pub round: u8,
    pub commitment: String,
    pub opens: u64,
    pub deadline: u64,
    pub check_by: u64,
    pub block: u64,
    pub fixed: bool,
}

impl<T> Duty<T> {
    pub fn update_window(
        &mut self,
        pending: bool,
        round: u8,
        commitment: &str,
        fresh: Option<Window>,
    ) {
        self.window = if pending {
            fresh.or_else(|| {
                self.window
                    .take()
                    .filter(|w| w.round == round && w.commitment.eq_ignore_ascii_case(commitment))
            })
        } else {
            None
        };
    }
}

// A foreground check can span both hide and return, even with no wallet change.
#[derive(Default)]
pub(super) struct Visibility(u64);
impl Visibility {
    pub fn changed(&mut self) {
        self.0 = self.0.wrapping_add(1);
    }
    pub fn ticket(&self) -> u64 {
        self.0
    }
    pub fn accepts(&self, ticket: u64, hidden: bool) -> bool {
        !hidden && self.0 == ticket
    }
}
