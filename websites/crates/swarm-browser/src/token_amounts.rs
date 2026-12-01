//! Exact display conversion. Token identity still comes from the deployment pin.
use swarm_core::{moderator::Uint256, Display};

pub(crate) fn decimal(value: Uint256, decimals: u8) -> String {
    let raw = value.to_decimal();
    if decimals == 0 {
        return raw;
    }
    let padded = format!("{:0>width$}", raw, width = decimals as usize + 1);
    let (whole, fraction) = padded.split_at(padded.len() - decimals as usize);
    let fraction = fraction.trim_end_matches('0');
    if fraction.is_empty() {
        whole.into()
    } else {
        format!("{whole}.{fraction}")
    }
}
pub(crate) fn describe(value: Uint256, display: Option<&Display>) -> String {
    match display {
        Some(d) => format!(
            "{} {} ({} base units)",
            decimal(value, d.decimals),
            d.symbol,
            value
        ),
        None => format!("{value} token base units"),
    }
}
pub(crate) fn parse(raw: &str, display: Option<&Display>) -> Result<Uint256, &'static str> {
    let raw = raw.trim();
    if raw.is_empty() || raw.len() > 200 {
        return Err("INVALID_FEE_AMOUNT");
    }
    let decimals = display.map(|d| d.decimals as usize).unwrap_or(0);
    let mut parts = raw.split('.');
    let whole = parts.next().unwrap_or("");
    let fraction = parts.next().unwrap_or("");
    if parts.next().is_some()
        || (whole.is_empty() && fraction.is_empty())
        || !whole.bytes().all(|b| b.is_ascii_digit())
        || !fraction.bytes().all(|b| b.is_ascii_digit())
        || fraction.len() > decimals
        || (decimals == 0 && raw.contains('.'))
    {
        return Err("INVALID_FEE_AMOUNT");
    }
    let scaled = format!(
        "{whole}{fraction}{:0<width$}",
        "",
        width = decimals - fraction.len()
    );
    let scaled = scaled.trim_start_matches('0');
    swarm_core::publisher::fee(if scaled.is_empty() { "0" } else { scaled })
        .map_err(|_| "FEE_OVERFLOW")
}
