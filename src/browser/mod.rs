//! Shared browser effects and presentation; application workflows stay in their role modules.
#[cfg(any(
    feature = "publisher",
    feature = "moderator",
    feature = "browser-check"
))]
pub(crate) mod coordination;
pub(crate) mod official;
#[cfg(any(
    feature = "publisher",
    feature = "moderator",
    feature = "browser-check"
))]
pub(crate) mod presentation;
#[cfg(any(
    feature = "publisher",
    feature = "moderator",
    feature = "browser-check"
))]
pub(crate) mod registration;
#[cfg(any(
    feature = "publisher",
    feature = "moderator",
    feature = "browser-check"
))]
pub(crate) mod token_amounts;
pub(crate) mod transport;
pub(crate) mod versioning;
#[cfg(any(
    feature = "publisher",
    feature = "moderator",
    feature = "browser-check"
))]
pub(crate) mod versions;
#[cfg(any(
    feature = "publisher",
    feature = "moderator",
    feature = "browser-check"
))]
pub(crate) mod wallet;

pub(crate) type BrowserResult<T> = std::result::Result<T, &'static str>;

/// Use the effective security origin, including in inherited-origin frames.
/// Opaque origins and insecure contexts cannot support the application safeguards.
pub(crate) fn application_origin() -> BrowserResult<String> {
    const ERROR: &str = "UNSAFE_APPLICATION_CONTEXT";
    let window = web_sys::window().ok_or(ERROR)?;
    let effective = js_sys::Reflect::get(window.as_ref(), &"origin".into())
        .map_err(|_| ERROR)?
        .as_string()
        .ok_or(ERROR)?;
    let origin = swarm_core::review::application_origin(&effective).map_err(|_| ERROR)?;
    if !js_sys::Reflect::get(window.as_ref(), &"isSecureContext".into())
        .map_err(|_| ERROR)?
        .as_bool()
        .unwrap_or(false)
    {
        return Err(ERROR);
    }
    Ok(origin)
}
