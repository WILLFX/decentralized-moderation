//! Pure postage primitives and the existing selected-wallet boundary.
//! Storage keys never authorize wallet transactions or moderation actions.
use k256::ecdsa::SigningKey;
use wasm_bindgen::prelude::*;

fn fail() -> JsValue {
    JsValue::from_str("INVALID_STORAGE_KEY_OR_STAMP")
}

#[wasm_bindgen(js_name = storageOwner)]
pub fn owner(secret: &[u8]) -> Result<String, JsValue> {
    let key = SigningKey::from_slice(secret).map_err(|_| fail())?;
    let public = key.verifying_key().to_encoded_point(false);
    let hash = swarm_core::keccak256_hex(&public.as_bytes()[1..]);
    Ok(format!("0x{}", &hash[26..]))
}

#[wasm_bindgen(js_name = storageStamp)]
pub fn stamp(
    secret: &[u8],
    chunk: &[u8],
    batch: &[u8],
    index: &[u8],
    timestamp: &[u8],
) -> Result<Vec<u8>, JsValue> {
    if chunk.len() != 32 || batch.len() != 32 || index.len() != 8 || timestamp.len() != 8 {
        return Err(fail());
    }
    if index[..2] != [0, 0] || index[2..4] != chunk[..2] || timestamp.iter().all(|b| *b == 0) {
        return Err(fail());
    }
    let key = SigningKey::from_slice(secret).map_err(|_| fail())?;
    let digest = swarm_core::keccak256_hex(&[chunk, batch, index, timestamp].concat());
    let mut message = b"\x19Ethereum Signed Message:\n32".to_vec();
    message.extend_from_slice(&hex::decode(&digest[2..]).map_err(|_| fail())?);
    let digest = hex::decode(&swarm_core::keccak256_hex(&message)[2..]).map_err(|_| fail())?;
    let (signature, recovery) = key.sign_prehash_recoverable(&digest).map_err(|_| fail())?;
    let mut stamp = [batch, index, timestamp].concat();
    stamp.extend_from_slice(&signature.to_bytes());
    stamp.push(recovery.to_byte() + 27);
    Ok(stamp)
}

#[wasm_bindgen(js_name = storageChunks)]
pub fn chunks(bytes: &[u8]) -> Result<JsValue, JsValue> {
    let result = js_sys::Array::new();
    for (address, data) in
        swarm_core::review::swarm_chunks(bytes).map_err(|e| JsValue::from_str(e.0))?
    {
        result.push(&js_sys::Array::of2(
            &address.into(),
            &js_sys::Uint8Array::from(data.as_slice()).into(),
        ));
    }
    Ok(result.into())
}

#[wasm_bindgen(js_name = storageHash)]
pub fn hash(bytes: &[u8]) -> String {
    swarm_core::keccak256_hex(bytes)
}

#[wasm_bindgen(js_name = storageProvider)]
pub fn provider() -> Result<JsValue, JsValue> {
    crate::browser::wallet::provider().map_err(JsValue::from_str)
}

// Advisory UI only. Upload still performs fresh custody, batch and byte checks.
pub(super) fn upload_state() -> (String, String, String) {
    use wasm_bindgen::JsCast;
    let state = js_sys::Reflect::get(&js_sys::global(), &"swarmStorageState".into())
        .ok()
        .and_then(|v| v.dyn_into::<js_sys::Function>().ok())
        .and_then(|f| f.call0(&JsValue::UNDEFINED).ok());
    let field = |name: &str| {
        state
            .as_ref()
            .and_then(|s| js_sys::Reflect::get(s, &name.into()).ok())
            .and_then(|v| v.as_string())
    };
    (
        field("action").unwrap_or_else(|| "wait".into()),
        field("reason")
            .unwrap_or_else(|| "Storage controls are loading. Keep your selected file.".into()),
        field("target").unwrap_or_else(|| "browser-storage".into()),
    )
}

pub(super) fn next_action() -> super::Result<()> {
    use wasm_bindgen::JsCast;
    let function = js_sys::Reflect::get(&js_sys::global(), &"swarmStorageAction".into())
        .map_err(|_| "BROWSER_STORAGE_ACTION_REQUIRED")?
        .dyn_into::<js_sys::Function>()
        .map_err(|_| "BROWSER_STORAGE_ACTION_REQUIRED")?;
    function
        .call0(&JsValue::UNDEFINED)
        .map_err(|_| "BROWSER_STORAGE_ACTION_REQUIRED")?;
    Ok(())
}

pub(super) async fn invoke(name: &str, bytes: &[u8], reference: &str) -> super::Result<Vec<u8>> {
    use wasm_bindgen::JsCast;
    let function = js_sys::Reflect::get(&js_sys::global(), &name.into())
        .map_err(|_| "BROWSER_STORAGE_ACTION_REQUIRED")?
        .dyn_into::<js_sys::Function>()
        .map_err(|_| "BROWSER_STORAGE_ACTION_REQUIRED")?;
    let pending = function
        .call2(
            &JsValue::UNDEFINED,
            &js_sys::Uint8Array::from(bytes).into(),
            &reference.into(),
        )
        .map_err(|_| "BROWSER_STORAGE_ACTION_REQUIRED")?;
    let value = wasm_bindgen_futures::JsFuture::from(js_sys::Promise::resolve(&pending))
        .await
        .map_err(|error| {
            match js_sys::Reflect::get(&error, &"code".into())
                .ok()
                .and_then(|v| v.as_string())
                .as_deref()
            {
                Some("UPLOAD_CONTENT_MISMATCH") => "UPLOAD_CONTENT_MISMATCH",
                Some("BROWSER_UPLOAD_NOT_SENT") => "BROWSER_UPLOAD_NOT_SENT",
                _ => "BROWSER_STORAGE_ACTION_REQUIRED",
            }
        })?;
    let data = value
        .dyn_into::<js_sys::Uint8Array>()
        .map_err(|_| "UPLOAD_CONTENT_MISMATCH")?;
    if data.length() as usize > swarm_core::review::MAX_REVIEW_BYTES {
        return Err("SWARM_SIZE_LIMIT");
    }
    Ok(data.to_vec())
}
