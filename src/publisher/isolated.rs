use super::*;
use wasm_bindgen::prelude::*;

thread_local! {
    static GUIDELINES: std::cell::OnceCell<Vec<u8>> = const { std::cell::OnceCell::new() };
}

pub(super) fn guidelines() -> Result<Vec<u8>> {
    GUIDELINES
        .with(|g| g.get().cloned())
        .ok_or("GUIDELINES_UNAVAILABLE")
}

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(catch, js_namespace = publisherSession, js_name = confirmRepeat)]
    pub(super) async fn confirm_repeat(message: &str) -> std::result::Result<JsValue, JsValue>;
    #[wasm_bindgen(catch, js_namespace = publisherSession, js_name = read)]
    pub(super) fn read(key: &str) -> std::result::Result<Option<String>, JsValue>;
    #[wasm_bindgen(catch, js_namespace = publisherSession, js_name = save)]
    pub(super) async fn save(key: &str, raw: &str) -> std::result::Result<JsValue, JsValue>;
    #[wasm_bindgen(catch, js_namespace = publisherSession, js_name = confirmDecline)]
    pub(super) async fn confirm_decline() -> std::result::Result<JsValue, JsValue>;
}

#[wasm_bindgen]
pub fn publisher_contracts() -> std::result::Result<js_sys::Array, JsValue> {
    crate::browser::official::journal_contracts()
}

#[wasm_bindgen]
pub fn start_isolated_publisher(
    event: web_sys::MessageEvent,
    bytes: Vec<u8>,
) -> std::result::Result<(), JsValue> {
    crate::browser::isolated::verify(&event, "weeb3:publisher:uploads-v1", &bytes)?;
    GUIDELINES
        .with(|g| g.set(bytes))
        .map_err(|_| JsValue::from_str("ALREADY_STARTED"))?;
    mount()
}
