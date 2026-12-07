//! Shared descriptions only; these functions never authorize actions.
use swarm_core::moderator::CaseInfo;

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
        0 => "LIST request: should this content be added to the index?".into(),
        1 => format!(
            "REMOVE request: should the listing from Case {} be removed from the index?",
            c.target_case_id
        ),
        _ => "Unsupported case type. Vote preparation is blocked.".into(),
    }
}

pub(crate) fn duration(seconds: u64) -> String {
    format!(
        "{}d {}h {}m {}s",
        seconds / 86400,
        seconds / 3600 % 24,
        seconds / 60 % 60,
        seconds % 60
    )
}

pub(crate) fn moment(seconds: u64) -> String {
    format!(
        "{} (UTC)",
        String::from(js_sys::Date::new(&((seconds as f64) * 1000.0).into()).to_iso_string())
    )
}
