//! Shared browser effects and presentation; application workflows stay in their role modules.
#[cfg(any(
    feature = "publisher",
    feature = "moderator",
    feature = "browser-check"
))]
pub(crate) mod coordination;
#[cfg(any(
    feature = "publisher",
    feature = "moderator",
    feature = "browser-check"
))]
pub(crate) mod interaction;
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

#[cfg(any(
    feature = "isolated-moderator",
    feature = "isolated-publisher",
    feature = "isolated-search"
))]
pub(crate) mod isolated {
    use wasm_bindgen::prelude::*;
    #[cfg(feature = "model-a-release")]
    pub const ORIGIN: &str = "https://weeb-3-model-a.github.io";
    #[cfg(not(feature = "model-a-release"))]
    pub const ORIGIN: &str = "https://localhost:8080";

    #[wasm_bindgen(js_name = modelAOrigin)]
    pub fn origin() -> String {
        ORIGIN.into()
    }

    pub fn verify(event: &web_sys::MessageEvent, scope: &str, rules: &[u8]) -> Result<(), JsValue> {
        let window = web_sys::window().ok_or("NO_WINDOW")?;
        let parent = window.parent()?.ok_or("NO_PARENT")?;
        if !window.is_secure_context()
            || window.location().href()? != "about:srcdoc"
            || js_sys::Reflect::get(&window, &"origin".into())?
                .as_string()
                .as_deref()
                != Some("null")
            || js_sys::Object::is(&window, &parent)
            || !event.is_trusted()
            || event.origin() != ORIGIN
            || !js_sys::Object::is(&js_sys::Reflect::get(event, &"source".into())?, &parent)
            || event.ports().length() != 1
            || event.data().as_string().as_deref() != Some(scope)
        {
            return Err("UNVERIFIED_APPLICATION_SESSION".into());
        }
        let profile = super::official::current().map_err(JsValue::from_str)?;
        swarm_core::review::verify_guideline_bytes(rules, &profile.deployment.guidelines.hash)
            .map(|_| ())
            .map_err(|e| JsValue::from_str(e.0))
    }
}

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
