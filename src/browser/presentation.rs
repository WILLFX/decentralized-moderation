//! Shared descriptions only; these functions never authorize actions.
use swarm_core::{
    moderator::{CaseInfo, OutcomeRecovery, SourceBlock, Uint256},
    ModeratorProfile,
};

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

pub(crate) fn draw_guidance(case: &CaseInfo, height: u64, r: &OutcomeRecovery) -> String {
    if height <= case.outcome_seed_block {
        format!(
            "Wait for a block after the draw target ({}).",
            case.outcome_seed_block
        )
    } else if r.cached() {
        "The original hash is saved without a time limit. Anyone can submit the draw transaction."
            .into()
    } else if height < r.recover_until {
        format!("Anyone can try to draw or save the original hash through block {} inclusive. A failed history read does not allow early expiry.", r.recover_until)
    } else if height == r.recover_until {
        "This is the last recovery block. A new draw would arrive too late. Refresh to check for a saved hash.".into()
    } else if case.challenges == 0 {
        "Recovery ended without a saved hash. An explicit expiry transaction can make the case unresolved and its fee refundable. No refund is established yet.".into()
    } else {
        format!("Recovery ended without a saved hash. An explicit expiry transaction can finalize the last completed outcome ({}). It is not final yet.", choice(case.action_type, case.preliminary))
    }
}

// The last challenge can change payouts even when it never replaces the draw.
// Only classify evidence from the authenticated December 18 implementation.
fn draw_round(c: &CaseInfo, r: Option<&OutcomeRecovery>) -> Option<u8> {
    let floor = c.reveals_a.min(c.reveals_b) >= 3;
    if c.phase != 5
        || c.finalized_at == 0
        || c.challenges > 2
        || c.ever_challenged != (c.challenges != 0)
        || c.reveals_a > c.commits_a
        || c.reveals_b > c.commits_b
        || !matches!((c.preliminary, c.tickets_approve), (1, 2..=3) | (2, 0..=1))
        || floor != (c.outcome_seed_block != 0)
    {
        return None;
    }
    if floor && (c.challenges == 0 || r?.cached()) {
        Some(c.challenges)
    } else if !floor || r?.expired {
        c.challenges.checked_sub(1)
    } else {
        None
    }
}

fn challenge_start(c: &CaseInfo, start: &CaseInfo) -> Option<()> {
    // Only schedule, committee progress, phase and counts may have changed.
    let expected = CaseInfo {
        phase: start.phase,
        phase_deadline: start.phase_deadline,
        finalized_at: 0,
        seed_block_b: start.seed_block_b,
        outcome_seed_block: 0,
        commits_a: start.commits_a,
        commits_b: start.commits_b,
        reveals_a: 0,
        reveals_b: 0,
        pooled_approve: start.pooled_approve,
        pooled_reject: start.pooled_reject,
        ..c.clone()
    };
    let a = start.pooled_approve;
    let b = start.pooled_reject;
    if *start != expected
        || !matches!(start.phase, 1 | 2)
        || start.commits_a > c.commits_a
        || start.commits_b > c.commits_b
        || u64::from(c.pooled_approve.checked_sub(a)?) + u64::from(c.pooled_reject.checked_sub(b)?)
            != u64::from(c.reveals_a) + u64::from(c.reveals_b)
    {
        return None;
    }
    Some(())
}

pub(crate) fn clear_tally(node: &web_sys::Element) {
    let _ = node.remove_attribute("data-read");
    let _ = node.remove_attribute("data-retry");
    node.set_text_content(None);
}

pub(crate) fn tally(
    node: web_sys::Element,
    p: &ModeratorProfile,
    id: Uint256,
    c: &CaseInfo,
    source: &SourceBlock,
    target: Option<&str>,
    recovery: Option<&OutcomeRecovery>,
) {
    use super::versioning as v;
    if c.phase != 5 || !swarm_core::versioning::is_chiado_dec18(&p.deployment) {
        return clear_tally(&node);
    }
    let key = format!("{}:{id}:{}", p.deployment.moderation.address, source.hash);
    if node.get_attribute("data-read").as_ref() == Some(&key) {
        return;
    }
    clear_tally(&node);
    if node.set_attribute("data-read", &key).is_err() {
        return;
    }
    let pool = format!(
        "Settlement pool {} approve, {} reject.",
        c.pooled_approve, c.pooled_reject
    );
    node.set_text_content(Some(&format!("Checking deciding tally… {pool}")));
    // Clearing and reopening the same case at the same block also starts a new read.
    let pending = node.first_child();
    let (p, c, source, target) = (
        p.clone(),
        c.clone(),
        source.clone(),
        target.map(str::to_owned),
    );
    let recovery = recovery.cloned();
    // Presentation only. No action waits for archive access or relies on these counts.
    wasm_bindgen_futures::spawn_local(async move {
        let read = async {
            let mut r = recovery;
            let query = r.is_none() && c.challenges > 0 && c.outcome_seed_block != 0;
            if query {
                let ctx = v::Context::at(source.clone());
                r = v::recovery(&p, &ctx, id, &c).await;
            }
            let round = draw_round(&c, r.as_ref())?;
            let retained = round != c.challenges;
            let history = retained && (c.reveals_a != 0 || c.reveals_b != 0);
            let (mut a, mut b) = (c.pooled_approve, c.pooled_reject);
            if history {
                if c.seed_block_a == 0 || c.seed_block_a >= source.number { return None; }
                let ctx = v::begin_at(&p, &format!("0x{:x}", c.seed_block_a)).await.ok()?;
                let time = super::transport::parse_block(&ctx.source).ok()?.timestamp;
                let (start, origin, _) = v::registered(&p, &ctx, id, time).await.ok()?;
                if time >= c.finalized_at || origin != target { return None; }
                v::finish(&p, &ctx).await.ok()?;
                challenge_start(&c, &start)?;
                (a, b) = (start.pooled_approve, start.pooled_reject);
            }
            if query || history {
                if !v::canonical(&p, &source).await.ok()? { return None; }
                v::chain(&p).await.ok()?;
            }
            if retained {
                // The public vote against the standing result predates the new committees.
                a = a.checked_sub(u32::from(c.preliminary == 2))?;
                b = b.checked_sub(u32::from(c.preliminary == 1))?;
            }
            let count = u64::from(a) + u64::from(b);
            if count < 6 + 7 * u64::from(round)
                || (a == 0 && c.tickets_approve != 0) || (b == 0 && c.tickets_approve != 3)
            { return None; }
            let note = if retained { " The last challenge left the earlier draw in place." } else { "" };
            Some(format!("Deciding round {round} (initial = 0) · {a} approve, {b} reject. {} of 3 tickets approved.{note} {pool}", c.tickets_approve))
        }.await;
        if pending.is_some()
            && node.first_child() == pending
            && node.get_attribute("data-read").as_ref() == Some(&key)
        {
            let text = read.unwrap_or_else(|| {
                let _ = node.set_attribute("data-retry", "");
                format!("Deciding tally unavailable. {pool}")
            });
            node.set_text_content(Some(&text));
        }
    });
}
