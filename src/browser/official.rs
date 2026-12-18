//! Fixed release identities. No files, URLs or addresses supplied by participants.
use super::BrowserResult;
use swarm_core::ModeratorProfile;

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
    SOURCES
        .iter()
        .map(|(name, raw)| {
            let mut profile = swarm_core::parse_profile(raw).map_err(|e| e.0)?;
            profile.browser_swarm_network = Some(10);
            profile.gateway_url = "https://lat-murmeldjur.github.io/weeb-3/testnet".into();
            Ok((
                *name,
                swarm_core::validate_profile(profile).map_err(|e| e.0)?,
            ))
        })
        .collect()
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
        .ok_or("UNKNOWN_OFFICIAL_VERSION")
}
