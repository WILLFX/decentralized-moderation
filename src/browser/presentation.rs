//! Shared descriptions only; these functions never authorize actions.
use swarm_core::moderator::CaseInfo;

// An app explanation alongside the verified document, never part of its bytes.
pub(crate) const CHIADO_DEC18_NOTE: &str = concat!(
    "A challenge needs three reveals in each new group for another draw. Otherwise the previous result stands. ",
    "If the initial case is unresolved, anyone can trigger a refund to the account that opened it. For removals, this is the removal requester. ",
    "Matching votes share the fee. Profit is uncertain. ",
    "At settlement, each loss or missed reveal adds eight days to the remaining freeze, starting then if none remains. ",
    "You must still reveal other votes while frozen. ",
    "The founders’ 2-of-3 Safe can propose a new contract for future cases with ten minutes’ notice. ",
    "Existing cases keep their rules."
);

pub(crate) fn choice(action_type: u8, vote: u8) -> &'static str {
    match (action_type, vote) {
        (0, 1) => "List this content",
        (0, 2) => "Do not list this content",
        (1, 1) => "Remove this listing",
        (1, 2) => "Keep this listing",
        _ => "Unknown choice — do not commit",
    }
}

pub(crate) fn question(c: &CaseInfo) -> String {
    match c.action_type {
        0 => "Should this content appear in search?".into(),
        1 => format!(
            "Should the listing approved in Case {} be removed from search?",
            c.target_case_id
        ),
        _ => "Unsupported case type. Vote preparation is blocked.".into(),
    }
}

pub(crate) fn duration(seconds: u64) -> String {
    let parts = [
        (seconds / 86400, "d"),
        (seconds / 3600 % 24, "h"),
        (seconds / 60 % 60, "m"),
        (seconds % 60, "s"),
    ];
    let text = parts
        .iter()
        .filter(|(value, _)| *value > 0)
        .map(|(value, unit)| format!("{value}{unit}"))
        .collect::<Vec<_>>()
        .join(" ");
    if text.is_empty() {
        "0s".into()
    } else {
        text
    }
}

pub(crate) fn moment(seconds: u64) -> String {
    format!(
        "{} (UTC)",
        String::from(js_sys::Date::new(&((seconds as f64) * 1000.0).into()).to_iso_string())
    )
}
