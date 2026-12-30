//! Three independent Swarm websites, selected explicitly when building Wasm.
#[cfg(any(target_arch = "wasm32", feature = "browser-check"))]
mod browser;
#[cfg(all(
    any(target_arch = "wasm32", feature = "browser-check"),
    any(feature = "moderator", feature = "browser-check")
))]
mod moderator;
#[cfg(all(
    any(target_arch = "wasm32", feature = "browser-check"),
    any(feature = "moderator", feature = "browser-check")
))]
pub use moderator::start;
#[cfg(all(
    any(target_arch = "wasm32", feature = "browser-check"),
    any(feature = "publisher", feature = "browser-check")
))]
mod publisher;
#[cfg(all(
    any(target_arch = "wasm32", feature = "browser-check"),
    any(feature = "publisher", feature = "browser-check")
))]
pub use publisher::start_publisher;
#[cfg(all(
    any(target_arch = "wasm32", feature = "browser-check"),
    any(feature = "search", feature = "browser-check")
))]
mod search;
#[cfg(all(
    any(target_arch = "wasm32", feature = "browser-check"),
    any(feature = "search", feature = "browser-check")
))]
pub use search::start_search;

#[cfg(all(
    target_arch = "wasm32",
    not(any(feature = "moderator", feature = "publisher", feature = "search"))
))]
compile_error!("Select one website: moderator, publisher or search.");
#[cfg(all(
    target_arch = "wasm32",
    any(
        all(feature = "moderator", feature = "publisher"),
        all(feature = "moderator", feature = "search"),
        all(feature = "publisher", feature = "search")
    )
))]
compile_error!("Build one website at a time; use build.sh all for all three.");

#[cfg(all(
    target_arch = "wasm32",
    any(feature = "moderator", feature = "publisher", feature = "search")
))]
#[wasm_bindgen::prelude::wasm_bindgen(start)]
pub fn main() -> Result<(), wasm_bindgen::JsValue> {
    // The isolated build stays inert until the authenticated port handshake.
    #[cfg(any(
        feature = "isolated-moderator",
        feature = "isolated-publisher",
        feature = "isolated-search"
    ))]
    return Ok(());
    #[cfg(all(feature = "moderator", not(feature = "isolated-moderator")))]
    return moderator::start();
    #[cfg(all(feature = "publisher", not(feature = "isolated-publisher")))]
    return publisher::start_publisher();
    #[cfg(all(feature = "search", not(feature = "isolated-search")))]
    return search::start_search();
}

// Native builds do not start browser APIs.
#[cfg(not(any(target_arch = "wasm32", feature = "browser-check")))]
pub fn start() -> Result<(), wasm_bindgen::JsValue> {
    Ok(())
}
#[cfg(not(any(target_arch = "wasm32", feature = "browser-check")))]
pub fn start_publisher() -> Result<(), wasm_bindgen::JsValue> {
    Ok(())
}
#[cfg(not(any(target_arch = "wasm32", feature = "browser-check")))]
pub fn start_search() -> Result<(), wasm_bindgen::JsValue> {
    Ok(())
}
