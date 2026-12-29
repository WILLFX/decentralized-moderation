//! Pure postage primitives and the existing selected-wallet boundary.
//! Storage keys never authorize wallet transactions or moderation actions.
use k256::ecdsa::SigningKey;
use primitive_types::U256;
use wasm_bindgen::prelude::*;

#[path = "postage.rs"]
mod postage;

const DEPTH: u8 = 18;

#[wasm_bindgen(js_name = storageFunding)]
pub fn funding(price: &str, minimum: &str, days: u32) -> Result<js_sys::Array, JsValue> {
    let parse = |s: &str| U256::from_str_radix(s, 16).map_err(|_| fail());
    let q = postage::funding(parse(price)?, parse(minimum)?, days.into(), DEPTH)
        .ok_or("Invalid storage amount.")?;
    Ok([q.initial, q.total, q.daily]
        .into_iter()
        .map(|n| JsValue::from_str(&n.to_string()))
        .collect())
}

fn calldata<const N: usize>((method, args): postage::Call<N>) -> String {
    format!(
        "{}{}",
        swarm_core::selector(method),
        hex::encode(args.as_flattened())
    )
}

fn word(s: &str) -> Result<postage::Word, JsValue> {
    let mut bytes = [0; 32];
    hex::decode_to_slice(s, &mut bytes).map_err(|_| "Invalid storage word.")?;
    Ok(bytes)
}

#[wasm_bindgen(js_name = storageTerms)]
pub fn terms(owner: &str) -> Result<String, JsValue> {
    Ok(hex::encode(
        postage::terms(word(owner)?, DEPTH, true).as_flattened(),
    ))
}

// Only fixed ABI operations. The caller retains its pinned RPC and receipt checks.
#[wasm_bindgen(js_name = storageCall)]
pub fn storage_call(op: &str, first: &str, second: &str) -> Result<String, JsValue> {
    Ok(match op {
        "price" => calldata(postage::PRICE),
        "minimum" => calldata(postage::MINIMUM),
        "paused" => calldata(postage::PAUSED),
        "bucket" => calldata(postage::MIN_BUCKET),
        "token" => calldata(postage::TOKEN),
        "decimals" => calldata(postage::DECIMALS),
        "balance" => calldata(postage::balance(word(first)?)),
        "allowance" => calldata(postage::allowance(word(first)?, word(second)?)),
        "batch" => calldata(postage::batch_info(word(first)?)),
        "remaining" => calldata(postage::remaining(word(first)?)),
        _ => return Err("Invalid storage query.".into()),
    })
}

#[wasm_bindgen(js_name = storageIntent)]
pub fn intent(
    op: &str,
    subject: &str,
    initial: &str,
    total: &str,
    nonce: &str,
) -> Result<String, JsValue> {
    let initial = U256::from_dec_str(initial).map_err(|_| "Invalid saved storage amount.")?;
    let cost = postage::total_cost(initial, DEPTH).ok_or("Invalid saved storage amount.")?;
    if cost.to_string() != total {
        return Err("Invalid saved storage amount.".into());
    }
    let subject = word(subject)?;
    Ok(match op {
        "approve" => calldata(postage::approve(subject, cost)),
        "create" => calldata(postage::create(subject, initial, DEPTH, word(nonce)?, true)),
        "topup" => calldata(postage::top_up(subject, initial)),
        _ => return Err("Invalid storage action.".into()),
    })
}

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
    if index[..2] != [0, 0]
        || index[2..4] != chunk[..2]
        || index[4..7] != [0, 0, 0]
        || index[7] >= 4
        || timestamp.iter().all(|b| *b == 0)
    {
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
pub(super) fn working() -> bool {
    super::doc()
        .get_element_by_id("browser-storage")
        .is_some_and(|panel| panel.has_attribute("aria-busy"))
}
pub(super) fn setup_label(target: &str) -> &'static str {
    match target {
        "postage-password" => "Create or restore storage",
        "postage-backup" => "Save storage backup",
        "postage-saved" => "Confirm saved backup",
        "postage-wallet" => "Connect storage wallet on Sepolia",
        "postage-quote" => "Review storage cost",
        "postage-pay" => "Review storage authorization",
        _ => "Set up storage",
    }
}

pub(super) fn upload_state() -> (String, String, String) {
    state("swarmStorageState", None, false)
}
pub(super) fn description_state(
    draft: Option<&super::Draft>,
    retry: bool,
) -> (String, String, String) {
    state("swarmDescriptionState", draft, retry)
}
fn state(method: &str, draft: Option<&super::Draft>, retry: bool) -> (String, String, String) {
    use wasm_bindgen::JsCast;
    let state = js_sys::Reflect::get(&js_sys::global(), &method.into())
        .ok()
        .and_then(|v| v.dyn_into::<js_sys::Function>().ok())
        .and_then(|f| match draft {
            Some(d) => f
                .call3(
                    &JsValue::UNDEFINED,
                    &d.meta_hash.clone().into(),
                    &js_sys::Uint8Array::from(d.bytes.as_slice()).into(),
                    &retry.into(),
                )
                .ok(),
            None => f.call0(&JsValue::UNDEFINED).ok(),
        });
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
                Some("BROWSER_UPLOAD_UNCERTAIN") => "BROWSER_UPLOAD_UNCERTAIN",
                Some("READBACK_UNAVAILABLE") => "READBACK_UNAVAILABLE",
                Some("CHECK_PREVIOUS_UPLOAD") => "CHECK_PREVIOUS_UPLOAD",
                Some("STORAGE_LOCKED") => "STORAGE_LOCKED",
                Some("STORAGE_PAYMENT_REQUIRED") => "STORAGE_PAYMENT_REQUIRED",
                Some("STORAGE_BATCH_REQUIRED" | "STORAGE_BATCH_EXPIRED") => {
                    "STORAGE_BATCH_REQUIRED"
                }
                _ => "BROWSER_STORAGE_ACTION_REQUIRED",
            }
        })?;
    let data = value
        .dyn_into::<js_sys::Uint8Array>()
        .map_err(|_| "READBACK_UNAVAILABLE")?;
    if data.length() as usize > swarm_core::review::MAX_REVIEW_BYTES {
        return Err("SWARM_SIZE_LIMIT");
    }
    Ok(data.to_vec())
}
