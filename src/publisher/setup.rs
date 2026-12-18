//! Bundled official deployment and optional local storage connection.
use super::*;
pub(super) fn upload_config(endpoint: &str, batch: &str, auth: &str) -> Result<Value> {
    swarm_core::review::resource_url(endpoint, "bytes", &format!("0x{}", "11".repeat(32)))
        .map_err(|e| e.0)?;
    if batch.len() != 64
        || !batch.bytes().all(|b| b.is_ascii_hexdigit())
        || batch.bytes().all(|b| b == b'0')
    {
        return Err("INVALID_BATCH");
    }
    if auth.len() > 8192 || auth.chars().any(|c| c.is_control()) {
        return Err("INVALID_UPLOAD_AUTHORIZATION");
    }
    let mut value = json!({"endpoint":endpoint,"postageBatchId":batch});
    if !auth.is_empty() {
        value["authorization"] = json!(auth);
    }
    Ok(value)
}

pub(super) async fn file_bytes(file: &web_sys::File, limit: usize) -> Result<Vec<u8>> {
    if file.size() > limit as f64 {
        return Err("FILE_SIZE_LIMIT");
    }
    let data = JsFuture::from(file.array_buffer())
        .await
        .map_err(|_| "FILE_READ_FAILED")?;
    let bytes = js_sys::Uint8Array::new(&data).to_vec();
    if bytes.len() > limit {
        return Err("FILE_SIZE_LIMIT");
    }
    Ok(bytes)
}

pub(super) fn official(a: &Rc<RefCell<App>>) -> Result<()> {
    let profile = crate::browser::official::current()?;
    input("contentgateway").set_value(&profile.gateway_url);
    crate::browser::versions::populate(&profile.deployment);
    let mut state = a.borrow_mut();
    state.profile = Some(profile);
    state.upload = Some(json!({"browser":true}));
    text("setup-feedback", "");
    Ok(())
}
pub(super) fn choose_version(a: &Rc<RefCell<App>>) -> Result<String> {
    let selected = crate::browser::official::select(&crate::browser::versions::choice())?;
    invalidate(a);
    a.borrow_mut().account = None;
    a.borrow_mut().profile = Some(selected.clone());
    crate::browser::versions::populate(&selected.deployment);
    text(
        "wallet",
        "Reconnect to inspect this official deployment's work.",
    );
    Ok("Official case version selected. Reconnect your wallet. Saved drafts and transaction history are retained.".into())
}
