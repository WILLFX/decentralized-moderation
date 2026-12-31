//! Fixed release identities. No files, URLs or addresses supplied by participants.
use super::BrowserResult;
use swarm_core::{ModeratorProfile, ProfilePurpose};

const SOURCES: &[(&str, &str)] = &[
    (
        "Current testnet",
        include_str!("../../deployments/chiado/profiles/raw/moderator.json"),
    ),
    (
        "Earlier December version",
        include_str!(
            "../../deployments/chiado/existing-work/moderation-20261202/raw/moderator.json"
        ),
    ),
    (
        "November deployment",
        include_str!(
            "../../deployments/chiado/existing-work/persistent-20261104/raw/moderator.json"
        ),
    ),
    (
        "Original testnet MVP",
        include_str!("../../deployments/chiado/existing-work/released-mvp/moderator.json"),
    ),
    (
        "Earlier workflow",
        include_str!("../../deployments/chiado/existing-work/earlier-workflow/moderator.json"),
    ),
];

pub(crate) fn profiles() -> BrowserResult<Vec<(&'static str, ModeratorProfile)>> {
    let mut out = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for &(name, raw) in SOURCES {
        let mut p = swarm_core::parse_profile(raw).map_err(|e| e.0)?;
        p.browser_swarm_network = Some(10);
        p.gateway_url = "https://lat-murmeldjur.github.io/weeb-3/testnet".into();
        let mut p = swarm_core::validate_profile(p).map_err(|e| e.0)?;
        if p.deployment.chain_id != 10200 {
            return Err("INVALID_NETWORK");
        }
        // Only the first bundled controller may start new work.
        if !out.is_empty() {
            p.purpose = ProfilePurpose::ExistingWork;
        }
        let others = swarm_core::versioning::other_versions(&p).map_err(|e| e.0)?;
        for profile in std::iter::once(p).chain(others) {
            if !seen.insert(profile.deployment.moderation.address.to_ascii_lowercase()) {
                return Err("INVALID_VERSION_PROFILE");
            }
            out.push((name, profile));
        }
    }
    Ok(out)
}

#[cfg(any(feature = "isolated-moderator", feature = "isolated-publisher"))]
pub(crate) fn journal_contracts() -> Result<js_sys::Array, wasm_bindgen::JsValue> {
    use wasm_bindgen::JsValue;
    Ok(profiles()
        .map_err(JsValue::from_str)?
        .into_iter()
        .map(|(_, p)| JsValue::from(p.deployment.moderation.address.to_ascii_lowercase()))
        .collect())
}

pub(crate) fn current() -> BrowserResult<ModeratorProfile> {
    Ok(profiles()?.remove(0).1)
}

pub(crate) fn select(address: &str) -> BrowserResult<ModeratorProfile> {
    profiles()?
        .into_iter()
        .find(|(_, p)| {
            p.deployment
                .moderation
                .address
                .eq_ignore_ascii_case(address)
        })
        .map(|(_, p)| p)
        .ok_or("UNKNOWN_CASE_VERSION")
}
