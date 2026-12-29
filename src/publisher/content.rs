//! Explicit public content upload/readback and separate-origin inspection.
use super::*;

// Never serialized. A local selection is not evidence of a Swarm read.
struct LocalInspection {
    reference: String,
    bytes: Vec<u8>,
    preview: Option<String>,
    acknowledged: Option<String>,
}

#[derive(Default)]
pub(super) struct ContentState {
    local: Option<LocalInspection>,
    pub(super) inspected_locally: bool,
    pub(super) bee_check: bool,
    pub checked: Option<(String, Vec<u8>)>,
    // A navigation request cannot attest to what loaded in another origin.
    candidate: Option<(String, bool)>,
    requested: Option<String>,
    external: Option<String>,
    pub mismatch: bool,
    acknowledged: Option<String>,
    ack_reason: Option<&'static str>,
    preview_url: Option<String>,
}
impl ContentState {
    fn forget_selection(&mut self) {
        if let Some(local) = self.local.take() {
            if let Some(url) = local.preview {
                let _ = web_sys::Url::revoke_object_url(&url);
            }
            el("local-image").remove_attribute("src").unwrap();
            text("local-text", "");
        }
        input("localack").set_checked(false);
        input("local-enlarge").set_checked(false);
    }

    fn confirmed_for(&self, expected: &str, bytes: &[u8]) -> bool {
        let identity = authoring::local_identity(expected);
        self.local.as_ref().is_some_and(|file| {
            file.reference == expected
                && file.bytes == bytes
                && input("localack").checked()
                && file.acknowledged.as_ref() == Some(&identity)
        }) || (self
            .checked
            .as_ref()
            .is_some_and(|(r, b)| r == expected && b == bytes)
            && input("contentack").checked()
            && !self.mismatch
            && self.acknowledged.as_ref() == Some(&identity))
    }

    pub(super) fn needs_inspection(&self) -> bool {
        self.local
            .as_ref()
            .is_none_or(|file| !self.confirmed_for(&file.reference, &file.bytes))
    }

    fn failed_upload(&mut self, code: &str, expected: &str, current_raw: Option<&str>) -> bool {
        if code != "UPLOAD_CONTENT_MISMATCH" || current_raw != Some(expected) {
            return false;
        }
        if let Some(url) = self.preview_url.take() {
            let _ = web_sys::Url::revoke_object_url(&url);
        }
        el("checked-image").remove_attribute("src").unwrap();
        journey::hidden("checked-preview", true);
        *self = Self {
            local: self.local.take(),
            mismatch: true,
            ..Self::default()
        };
        true
    }
}
pub(super) fn clear(a: &Rc<RefCell<App>>) {
    a.borrow_mut().content.forget_selection();
    input("enlarge").set_checked(false);
    if let Some(url) = a.borrow_mut().content.preview_url.take() {
        let _ = web_sys::Url::revoke_object_url(&url);
    }
    el("checked-image").remove_attribute("src").unwrap();
    journey::hidden("checked-preview", true);
    a.borrow_mut().content = ContentState::default();

    input("contentack").set_checked(false);
    text("content-feedback", "");
    text("contentack-error", "");
    text("inspection-feedback", "");
}
pub(super) fn description_changed(a: &Rc<RefCell<App>>) {
    if let Some(local) = &mut a.borrow_mut().content.local {
        local.acknowledged = None;
        input("localack").set_checked(false);
    }
    if a.borrow().content.acknowledged.is_some() {
        a.borrow_mut().content.acknowledged = None;
        a.borrow_mut().content.ack_reason = Some("The description changed. Confirm it still describes the same inspected content; no reupload is needed.");
        input("contentack").set_checked(false);
        text("content-ack-help", "The description changed. Confirm it still describes the same inspected content; no reupload is needed.");
    }
}
fn raster_type(bytes: &[u8]) -> Option<(&'static str, &'static str)> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some(("image/png", "png"))
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        Some(("image/jpeg", "jpg"))
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some(("image/gif", "gif"))
    } else if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some(("image/webp", "webp"))
    } else {
        None
    }
}
fn image_url(bytes: &[u8]) -> Result<Option<String>> {
    let Some((mime, _)) = raster_type(bytes) else {
        return Ok(None);
    };
    let parts = js_sys::Array::new();
    parts.push(&js_sys::Uint8Array::from(bytes));
    let options = web_sys::BlobPropertyBag::new();
    options.set_type(mime);
    let blob = web_sys::Blob::new_with_u8_array_sequence_and_options(&parts, &options)
        .map_err(|_| "EXPORT_FAILED")?;
    web_sys::Url::create_object_url_with_blob(&blob)
        .map(Some)
        .map_err(|_| "EXPORT_FAILED")
}

fn show_checked(a: &Rc<RefCell<App>>) -> Result<()> {
    if let Some(url) = a.borrow_mut().content.preview_url.take() {
        let _ = web_sys::Url::revoke_object_url(&url);
    }
    el("checked-image").remove_attribute("src").unwrap();
    journey::hidden("checked-preview", true);
    let s = a.borrow();
    let (r, bytes) = s.content.checked.as_ref().ok_or("CONTENT_BYTES_REQUIRED")?;
    if reference()?.as_str() != r {
        return Err("CONTENT_INSPECTION_REQUIRED");
    }
    let Some(url) = image_url(bytes)? else {
        return Ok(());
    };
    drop(s);
    el("checked-image").set_attribute("src", &url).unwrap();
    a.borrow_mut().content.preview_url = Some(url);
    journey::hidden("checked-preview", false);
    Ok(())
}
fn reference() -> Result<String> {
    swarm_core::publisher::normalize_reference(&value("reference")).map_err(|e| e.0)
}
fn viewer_for(r: &str, collection: bool) -> Result<(String, String)> {
    if cfg!(feature = "isolated-publisher") {
        return Err("SEPARATE_CONTENT_ORIGIN_REQUIRED");
    }
    let path = if collection { "bzz" } else { "bytes" };
    let origin = crate::browser::application_origin()?;
    let url = swarm_core::review::separate_content_url(&value("contentgateway"), path, r, &origin)
        .map_err(|e| e.0)?;
    Ok((url.clone(), format!("{r}|{path}|{url}")))
}
fn viewer_target(s: &ContentState) -> Result<(String, String)> {
    if let Some((address, collection)) = &s.candidate {
        viewer_for(address, *collection)
    } else {
        viewer_for(&reference()?, input("contentcollection").checked())
    }
}

pub(super) fn external_confirmed(s: &ContentState) -> bool {
    s.checked.is_none()
        && reference().is_ok_and(|address| {
            viewer_for(&address, input("contentcollection").checked())
                .is_ok_and(|(_, key)| s.external.as_ref() == Some(&key))
        })
}

pub(super) fn cancel_external(a: &Rc<RefCell<App>>) {
    let mut s = a.borrow_mut();
    s.content.candidate = None;
    s.content.requested = None;
}

pub(super) fn external_pending(a: &Rc<RefCell<App>>) -> bool {
    a.borrow().content.candidate.is_some()
}

pub(super) fn gateway_changed(a: &Rc<RefCell<App>>) {
    let mut s = a.borrow_mut();
    s.content.requested = None;
    if s.content.external.is_some() && !external_confirmed(&s.content) {
        s.content.external = None;
        if s.content.checked.is_none() {
            s.content.acknowledged = None;
            input("contentack").set_checked(false);
            text(
                "inspection-feedback",
                "Viewer address changed. Inspect this content again.",
            );
        }
    }
}

pub(super) fn ready(a: &Rc<RefCell<App>>) -> bool {
    let Ok(r) = reference() else { return false };
    let s = a.borrow();
    !s.assets.replacing()
        && !s.content.mismatch
        && input("contentack").checked()
        && s.content.acknowledged.as_deref() == Some(authoring::inspection_identity().as_str())
        && (s
            .content
            .checked
            .as_ref()
            .is_some_and(|(saved, _)| *saved == r && !input("contentcollection").checked())
            || external_confirmed(&s.content))
}
pub(super) fn require(a: &Rc<RefCell<App>>) -> Result<()> {
    if ready(a) {
        Ok(())
    } else {
        Err("CONTENT_INSPECTION_REQUIRED")
    }
}
// Switching a picker never changes the reviewed asset. Only a successful
// readback or the user’s explicit acceptance of a separate inspection can replace it.
fn activate(a: &Rc<RefCell<App>>, address: &str, collection: bool) {
    let changed = reference().ok().as_deref() != Some(address)
        || input("contentcollection").checked() != collection;
    if changed {
        clear(a);
        input("reference").set_value(address);
        input("contentcollection").set_checked(collection);
        invalidate_review(a);
    }
    input("contentfile").set_value("");
    input("entry-external").set_checked(false);
    let mut state = a.borrow_mut();
    state.content.forget_selection();
    state.assets.pending = None;
    state.assets.recovery = assets::LocalRecovery::None;
    state.content.candidate = None;
    state.content.requested = None;
    state.assets.editing_link = false;
    state.content.bee_check = false;
    drop(state);
    text(
        "content-file-note",
        "Select another local file to replace the current content.",
    );
    text("format-help", "");
    text("prepare-feedback", "");
    text("reference-error", "");
    let _ = el("reference-entry").remove_attribute("aria-invalid");
    authoring::save_tab(a);
    validation::refresh(a);
}

// Standalone Bee has no encrypted browser postage journal. Keep only a
// read-first hint for the exact bytes, never an endpoint or credentials.
#[cfg(not(feature = "isolated-publisher"))]
fn bee_key(reference: &str) -> String {
    format!("publisher-bee-unverified-v1-{reference}")
}

pub(super) async fn selected(a: &Rc<RefCell<App>>) -> Result<String> {
    a.borrow_mut().content.forget_selection();
    let Some(file) = input("contentfile").files().and_then(|files| files.get(0)) else {
        return Ok("No file selected. The active content is unchanged.".into());
    };
    cancel_external(a);
    let epoch = a.borrow().epoch;
    text("content-file-note", "Reading the selected local file…");
    let bytes = match setup::file_bytes(&file, swarm_core::review::MAX_REVIEW_BYTES).await {
        Ok(bytes) => bytes,
        Err(code) => {
            input("contentfile").set_value("");
            text(
                "content-file-note",
                "File unavailable. Choose a supported file. The active asset is unchanged.",
            );
            return Err(code);
        }
    };
    active(a, epoch)?;
    let expected = swarm_core::review::swarm_reference(&bytes).map_err(|e| e.0)?;
    let preview = image_url(&bytes).unwrap_or(None);
    if let Some(url) = &preview {
        el("local-image").set_attribute("src", url).unwrap();
    }
    let plain = if preview.is_none() && file.type_().eq_ignore_ascii_case("text/plain") {
        std::str::from_utf8(&bytes)
            .ok()
            .filter(|t| !t.trim().is_empty())
    } else {
        None
    };
    text("local-text", plain.unwrap_or_default());
    journey::hidden("local-text", plain.is_none());
    journey::hidden("local-preview", preview.is_none());
    text(
        "local-help",
        if preview.is_some() || plain.is_some() {
            "Local preview only. If it fails, inspect the original on your device before making it public."
        } else {
            "No inline preview. Inspect the original on your device before making it public."
        },
    );
    a.borrow_mut().content.local = Some(LocalInspection {
        reference: expected.clone(),
        bytes,
        preview,
        acknowledged: None,
    });
    #[cfg(not(feature = "isolated-publisher"))]
    let previous_send = authoring::storage()
        .ok()
        .and_then(|store| store.get_item(&bee_key(&expected)).ok().flatten())
        .is_some();
    let current = reference().unwrap_or_default();
    let chosen = assets::LocalFile {
        name: file.name(),
        reference: expected,
    };
    let selection =
        a.borrow_mut()
            .assets
            .choose(chosen, &current, input("contentcollection").checked());
    #[cfg(not(feature = "isolated-publisher"))]
    if previous_send {
        let mut state = a.borrow_mut();
        state.assets.recovery = assets::LocalRecovery::Check;
        state.content.bee_check = false;
    }
    if selection == assets::Selection::Current {
        a.borrow_mut().content.bee_check = false;
        text(
            "content-file-note",
            "The local file matches the active reference.",
        );
        authoring::save_tab(a);
        return Ok(
            "Local bytes match. Check the Swarm copy before considering another upload.".into(),
        );
    }
    if selection != assets::Selection::Resume {
        a.borrow_mut().content.bee_check = false;
    }
    let mime = file.type_().to_ascii_lowercase();
    if current.is_empty() && !a.borrow().format_chosen && mime.contains('/') && mime.len() <= 255 {
        input("contenttype").set_value(&mime);
    }
    text(
        "content-file-note",
        &format!(
            "Selected on this device · {} ({} bytes). The filename is not published.",
            file.name(),
            file.size()
        ),
    );
    text(
        "format-help",
        if !mime.is_empty() && mime != value("contenttype") {
            "The selected file reports a different format. Check Format before publishing."
        } else {
            ""
        },
    );
    authoring::save_tab(a);
    validation::refresh(a);
    Ok(match selection {
        assets::Selection::Resume=>"The reselected bytes match the saved selection.",
        assets::Selection::Different=>"Different bytes selected. This file will not replace the active content until verified.",
        _=>"File selected. Nothing has been uploaded by this action.",
    }.into())
}

pub(super) fn apply_bee(a: &Rc<RefCell<App>>) -> Result<String> {
    if a.borrow().profile.is_none() {
        return Err("PROFILE_REQUIRED");
    }

    a.borrow_mut().upload = None;
    let config = setup::upload_config(
        value("beeendpoint").trim(),
        value("beebatch").trim(),
        &value("beeauth"),
    )?;
    a.borrow_mut().upload = Some(config);
    for id in ["beeendpoint", "beebatch", "beeauth"] {
        validation::field(id, None);
    }
    let message =
        "Bee upload settings applied. The active content and its inspection are unchanged.";
    text("content-feedback", message);
    Ok(message.into())
}
pub(super) async fn upload(a: &Rc<RefCell<App>>) -> ActionResult<String> {
    if a.borrow().profile.is_none() {
        return Err("PROFILE_REQUIRED".into());
    }
    let epoch = a.borrow().epoch;
    let config = a.borrow().upload.clone().ok_or("UPLOAD_CONFIG_REQUIRED")?;
    let file = input("contentfile")
        .files()
        .and_then(|f| f.get(0))
        .ok_or("CONTENT_FILE_REQUIRED")?;
    let bytes = setup::file_bytes(&file, swarm_core::review::MAX_REVIEW_BYTES).await?;
    let expected = swarm_core::review::swarm_reference(&bytes).map_err(|e| e.0)?;
    active(a, epoch)?;
    if !a.borrow().assets.accepts_upload(&expected) {
        return Err("RESELECT_CONTENT".into());
    }
    let checking = if config["browser"] == true {
        storage::upload_state().0 == "verify"
    } else {
        a.borrow().content.bee_check
    };
    if config["browser"] == true {
        let (action, reason, _) = storage::upload_state();
        if !["upload", "retry", "verify"].contains(&action.as_str()) {
            return Err(ActionFailure {
                code: "BROWSER_UPLOAD_NOT_SENT",
                message: Some(format!(
                    "No content bytes were sent in this attempt. {reason}"
                )),
            });
        }
    }
    let inspected = a.borrow().content.confirmed_for(&expected, &bytes);
    if !checking && !inspected {
        return Err("LOCAL_INSPECTION_REQUIRED".into());
    }
    text(
        "content-feedback",
        &if checking {
            format!("Checking the earlier upload at {expected}. No new content is being sent.")
        } else {
            format!("Uploading the selected file as public raw bytes. Expected reference: {expected}. An interrupted response may still have published bytes; no automatic retry is made.")
        },
    );
    #[cfg(not(feature = "isolated-publisher"))]
    if !checking && config["browser"] != true {
        let store = authoring::storage().map_err(|_| "BEE_RECOVERY_REQUIRED")?;
        let key = bee_key(&expected);
        let prior = store.get_item(&key).map_err(|_| "BEE_RECOVERY_REQUIRED")?;
        if prior.is_some() && a.borrow().assets.recovery != assets::LocalRecovery::Retry {
            a.borrow_mut().content.bee_check = true;
            return Err("CHECK_PREVIOUS_UPLOAD".into());
        }
        store
            .set_item(&key, "pending")
            .map_err(|_| "BEE_RECOVERY_REQUIRED")?;
    }
    let result = if checking {
        io::verify_upload(&config, &bytes, &expected).await
    } else {
        io::upload_bytes(&config, &bytes, &expected).await
    };
    if let Err(code) = result {
        active(a, epoch)?;
        let current = reference()
            .ok()
            .filter(|_| !input("contentcollection").checked());
        let invalidated = a
            .borrow_mut()
            .content
            .failed_upload(code, &expected, current.as_deref());
        if invalidated {
            input("contentack").set_checked(false);
            invalidate_review(a);
        }
        let message=match code{
            "UPLOAD_CONTENT_MISMATCH"=>"Retrieved bytes differ from the selected file. Do not acknowledge them. Check the reference and source.",
            "BROWSER_UPLOAD_NOT_SENT"|"BROWSER_STORAGE_ACTION_REQUIRED"|"STORAGE_LOCKED"|"STORAGE_PAYMENT_REQUIRED"|"STORAGE_BATCH_REQUIRED"|"UPLOAD_FAILED" if !checking =>
                "No new bytes sent. Check storage access and available postage.",
            "CHECK_PREVIOUS_UPLOAD"=>"Another attempt is recorded. Check the previous upload before retrying.",
            "READBACK_UNAVAILABLE"=>"Readback unavailable. This does not show that the upload failed. Check again before resending.",
            _ if checking=>"Could not retrieve the earlier upload. This check sent no content.",
            "UPLOAD_HTTP_ERROR"=>"Bee did not accept the upload as complete. Check the expected reference before retrying.",
            "UPLOAD_REFERENCE_MISMATCH"=>"Bee returned another reference. The selected file is not verified.",
            _=>"The send was interrupted or unconfirmed. Check the expected reference before retrying.",
        };
        if config["browser"] != true {
            if checking && code != "UPLOAD_CONTENT_MISMATCH" {
                let mut state = a.borrow_mut();
                state.content.bee_check = false;
                state.assets.recovery = assets::LocalRecovery::Retry;
            } else {
                a.borrow_mut().content.bee_check = true;
            }
        }
        return Err(ActionFailure {
            code,
            message: Some(format!("{message} Expected reference: {expected}")),
        });
    }
    active(a, epoch)?;
    if !a.borrow_mut().assets.accept_file(&expected) {
        return Err("RESELECT_CONTENT".into());
    }
    install_verified(a, expected, bytes, true)?;

    let message = if checking {
        "Earlier upload verified. No bytes resent."
    } else {
        "File published and verified. No case submitted."
    }
    .to_owned();
    text("content-feedback", &message);
    Ok(message)
}
pub(super) async fn use_reference(a: &Rc<RefCell<App>>, saved_file: bool) -> Result<String> {
    let raw = if saved_file {
        a.borrow().assets.recovery_reference().to_owned()
    } else {
        value("reference-entry")
    };
    let address =
        swarm_core::publisher::normalize_reference(raw.trim()).map_err(|_| "INVALID_REFERENCE")?;
    let collection = !saved_file && input("entry-collection").checked();
    let external = !saved_file && input("entry-external").checked();
    if collection || external {
        if cfg!(feature = "isolated-publisher") {
            return Err("COLLECTION_VIEWER_REQUIRED");
        }
        let mut s = a.borrow_mut();
        s.content.candidate = Some((address, collection));
        s.content.requested = None;
        s.assets.editing_link = true;
        drop(s);
        authoring::save_tab(a);
        let _ = el("inspection-tools").set_attribute("open", "");
        return Ok("Open the candidate below. Your active content stays in place until you accept the replacement.".into());
    }
    if saved_file && a.borrow().assets.recovery != assets::LocalRecovery::None {
        let epoch = a.borrow().epoch;
        let result = read_reference(a, address, true).await;
        if let Err(code) = result {
            active(a, epoch)?;
            if matches!(
                code,
                "CONTENT_REFERENCE_MISMATCH" | "CANCELLED" | "CONTEXT_CHANGED"
            ) {
                return Err(code);
            }
            a.borrow_mut().assets.recovery = assets::LocalRecovery::Retry;
            return Err("LOCAL_COPY_AVAILABLE");
        }
        return result;
    }
    if reference().ok().as_ref() == Some(&address)
        && !input("contentcollection").checked()
        && a.borrow()
            .content
            .checked
            .as_ref()
            .is_some_and(|(saved, _)| saved == &address)
    {
        activate(a, &address, false);
        return Ok("These bytes are already verified. Your inspection is unchanged.".into());
    }
    read_reference(a, address, true).await
}
pub(super) async fn check(a: &Rc<RefCell<App>>) -> Result<String> {
    if input("contentcollection").checked() {
        return Err("COLLECTION_VIEWER_REQUIRED");
    }
    read_reference(a, reference()?, false).await
}
async fn read_reference(a: &Rc<RefCell<App>>, r: String, replacing: bool) -> Result<String> {
    let epoch = a.borrow().epoch;
    let feedback = if replacing {
        "content-feedback"
    } else {
        "inspection-feedback"
    };
    let browser_profile = {
        let state = a.borrow();
        state.profile.clone().filter(|p| {
            p.browser_swarm_network.is_some()
                && state
                    .upload
                    .as_ref()
                    .is_none_or(|upload| upload["browser"] == true)
                && value("contentgateway") == p.gateway_url
        })
    };
    let config = a.borrow().upload.clone().or_else(|| {
        if value("contentgateway").is_empty() {
            None
        } else {
            Some(json!({"endpoint":value("contentgateway")}))
        }
    });

    let bytes = if let Some(profile) = browser_profile {
        let weak = Rc::downgrade(a);
        let expected = r.clone();
        crate::browser::transport::read_swarm_resource(
            &profile,
            &r,
            move || {
                weak.upgrade()
                    .is_some_and(|app| active(&app, epoch).is_ok())
                    && (replacing || reference().ok().as_ref() == Some(&expected))
            },
            move |message| text(feedback, &message),
        )
        .await?
    } else {
        io::content_bytes(&config.ok_or("CONTENT_ENDPOINT_REQUIRED")?, &r).await?
    };
    active(a, epoch)?;
    if swarm_core::review::verify_reference(&bytes, &r).is_err() {
        let current = reference()
            .ok()
            .filter(|_| !input("contentcollection").checked());
        if a.borrow_mut()
            .content
            .failed_upload("UPLOAD_CONTENT_MISMATCH", &r, current.as_deref())
        {
            input("contentack").set_checked(false);
            invalidate_review(a);
        }
        return Err("CONTENT_REFERENCE_MISMATCH");
    }
    install_verified(a, r, bytes, replacing)?;
    let message = if ready(a) {
        "Swarm bytes verified. Your inspection still matches."
    } else {
        "Swarm reference verified. Check the content and description before continuing."
    };
    text(feedback, message);
    Ok(message.into())
}

// Call only after successful verification. The file picker and its evidence
// are cleared on activation, so compare the exact bytes and fields first.
fn install_verified(
    a: &Rc<RefCell<App>>,
    r: String,
    bytes: Vec<u8>,
    replacing: bool,
) -> Result<()> {
    #[cfg(not(feature = "isolated-publisher"))]
    if let Ok(store) = authoring::storage() {
        let _ = store.remove_item(&bee_key(&r));
    }
    let carry = replacing && a.borrow().content.confirmed_for(&r, &bytes);
    if replacing {
        activate(a, &r, false);
    }
    {
        let mut state = a.borrow_mut();
        let content = &mut state.content;
        if content.external.take().is_some() {
            input("contentack").set_checked(false);
            content.acknowledged = None;
        }
        content.mismatch = false;
        content.ack_reason = None;
        content.checked = Some((r, bytes));
        if carry {
            content.inspected_locally = true;
            if !area("description").value().trim().is_empty() {
                content.acknowledged = Some(authoring::inspection_identity());
                input("contentack").set_checked(true);
            }
        }
    }
    show_checked(a)
}

pub(super) fn download(a: &Rc<RefCell<App>>) -> Result<String> {
    let s = a.borrow();
    let (r, bytes) = s.content.checked.as_ref().ok_or("CONTENT_BYTES_REQUIRED")?;
    if *r != reference()? {
        return Err("CONTENT_INSPECTION_REQUIRED");
    }
    let parts = js_sys::Array::new();
    parts.push(&js_sys::Uint8Array::from(bytes.as_slice()));
    let options = web_sys::BlobPropertyBag::new();
    let (mime, extension) = raster_type(bytes).unwrap_or(("application/octet-stream", "bin"));
    options.set_type(mime);
    let blob = web_sys::Blob::new_with_u8_array_sequence_and_options(&parts, &options)
        .map_err(|_| "EXPORT_FAILED")?;
    let url = web_sys::Url::create_object_url_with_blob(&blob).map_err(|_| "EXPORT_FAILED")?;
    let link = doc()
        .create_element("a")
        .unwrap()
        .dyn_into::<web_sys::HtmlAnchorElement>()
        .unwrap();
    link.set_href(&url);
    link.set_download(&format!("swarm-content-{}.{}", &r[2..10], extension));
    link.click();
    web_sys::Url::revoke_object_url(&url).map_err(|_| "EXPORT_FAILED")?;
    let message = "Download started for the verified bytes. Raster images use their checked file type; other content uses a safe binary download. External gateway availability is separate from this verification.";
    text("inspection-feedback", message);
    Ok(message.into())
}
pub(super) fn bind(a: &Rc<RefCell<App>>) -> std::result::Result<(), JsValue> {
    let state = a.clone();
    let local_ack = Closure::<dyn FnMut()>::new(move || {
        if let Some(local) = &mut state.borrow_mut().content.local {
            local.acknowledged = input("localack")
                .checked()
                .then(|| authoring::local_identity(&local.reference));
        }
        progress::render(&state);
    });
    el("localack")
        .add_event_listener_with_callback("change", local_ack.as_ref().unchecked_ref())?;
    local_ack.forget();
    for (id, event) in [
        ("reference-entry", "input"),
        ("entry-collection", "change"),
        ("entry-external", "change"),
    ] {
        let state = a.clone();
        let update = Closure::<dyn FnMut()>::new(move || {
            if state.borrow().busy {
                return;
            }
            let link = value("reference-entry");
            text("reference-error", "");
            let _ = el("reference-entry").remove_attribute("aria-invalid");
            let collection = input("entry-collection").checked();
            let mut s = state.borrow_mut();
            s.content.candidate = None;
            s.content.requested = None;
            s.assets.editing_link = !link.trim().is_empty()
                && (swarm_core::publisher::normalize_reference(link.trim()).ok()
                    != reference().ok()
                    || collection != input("contentcollection").checked()
                    || reference().is_err());
            s.assets.link = link;
            s.assets.collection = collection;
            drop(s);
            text("content-feedback", "");
            text("prepare-feedback", "");
            authoring::save_tab(&state);
            progress::render(&state);
        });
        el(id).add_event_listener_with_callback(event, update.as_ref().unchecked_ref())?;
        update.forget();
    }
    let state = a.clone();
    let keep = Closure::<dyn FnMut()>::new(move || {
        if state.borrow().busy {
            return;
        }
        input("contentfile").set_value("");
        input("entry-external").set_checked(false);
        let _ = el("reference-entry").remove_attribute("aria-invalid");
        text("reference-error", "");
        {
            let mut s = state.borrow_mut();
            s.content.candidate = None;
            s.content.requested = None;
            s.content.forget_selection();
            s.assets.recovery = assets::LocalRecovery::None;
            s.assets.pending = None;
            s.assets.editing_link = false;
            s.content.bee_check = false;
            if reference().is_err() {
                s.assets.link.clear();
                s.assets.collection = false;
                input("reference-entry").set_value("");
                input("entry-collection").set_checked(false);
            }
        }
        text(
            "content-file-note",
            "Select a file to check its storage requirements.",
        );
        for id in ["content-feedback", "prepare-feedback", "format-help"] {
            text(id, "");
        }
        authoring::save_tab(&state);
        validation::refresh(&state);
        progress::render(&state);
    });
    el("keep-content").add_event_listener_with_callback("click", keep.as_ref().unchecked_ref())?;
    keep.forget();
    let state = a.clone();
    let ack = Closure::<dyn FnMut()>::new(move || {
        state.borrow_mut().content.acknowledged = if input("contentack").checked() {
            Some(authoring::inspection_identity())
        } else {
            None
        };
        state.borrow_mut().content.ack_reason = None;
        progress::render(&state);
    });
    el("contentack").add_event_listener_with_callback("change", ack.as_ref().unchecked_ref())?;
    ack.forget();

    let state = a.clone();
    let next = Closure::<dyn FnMut()>::new(move || {
        if state.borrow().busy {
            return;
        }
        let browser = state
            .borrow()
            .upload
            .as_ref()
            .is_some_and(|config| config["browser"] == true);
        let action = storage::upload_state().0;
        if browser && !["upload", "retry", "verify"].contains(&action.as_str()) {
            if let Err(code) = storage::next_action() {
                text("content-feedback", &help(code));
            }
        } else {
            dispatch(state.clone(), Action::UploadContent);
        }
    });
    el("uploadcontent").add_event_listener_with_callback("click", next.as_ref().unchecked_ref())?;
    next.forget();
    let state = a.clone();
    let storage_changed = Closure::<dyn FnMut()>::new(move || progress::render(&state));
    doc().add_event_listener_with_callback(
        "publisher-storage-state",
        storage_changed.as_ref().unchecked_ref(),
    )?;
    storage_changed.forget();
    let state = a.clone();
    let open = Closure::<dyn FnMut(web_sys::Event)>::new(move |e: web_sys::Event| {
        if state.borrow().busy {
            e.prevent_default();
            return;
        }
        let target = viewer_target(&state.borrow().content);
        match target {
            Ok((url, key)) => {
                el("contentviewer").set_attribute("href", &url).unwrap();
                state.borrow_mut().content.requested = Some(key);
                progress::render(&state);
            }
            Err(code) => {
                e.prevent_default();
                text("content-feedback", &help(code));
                // Opening and checking content share the same gateway validation.
                validation::action_error(Action::CheckContent, code);
            }
        }
    });
    el("contentviewer").add_event_listener_with_callback("click", open.as_ref().unchecked_ref())?;
    open.forget();
    let state = a.clone();
    let accept = Closure::<dyn FnMut()>::new(move || {
        if state.borrow().busy {
            return;
        }
        let target = viewer_target(&state.borrow().content);
        let Ok((_, key)) = target else {
            return;
        };
        let candidate = {
            let s = state.borrow();
            if s.content.requested.as_ref() != Some(&key) {
                return;
            }
            s.content.candidate.clone()
        };
        if let Some((address, collection)) = candidate {
            if state.borrow().content.mismatch && reference().ok().as_ref() == Some(&address) {
                return;
            }
            activate(&state, &address, collection);
        }
        let mut s = state.borrow_mut();
        s.content.requested = None;
        if s.content.checked.is_none() && !s.content.mismatch {
            s.content.external = Some(key);
            s.content.acknowledged = None;
            input("contentack").set_checked(false);
            text(
                "inspection-feedback",
                "You confirmed external inspection. Publisher has not authenticated these bytes.",
            );
        }
        drop(s);
        progress::render(&state);
        let _ = input("contentack").focus();
    });
    el("accept-external")
        .add_event_listener_with_callback("click", accept.as_ref().unchecked_ref())?;
    accept.forget();
    Ok(())
}
pub(super) fn render(a: &Rc<RefCell<App>>) {
    let s = a.borrow();
    let inspection = el("content-inspection");
    let inspection_host = el(if s.journey.view == journey::View::Review {
        "review-inspection"
    } else {
        "editor-inspection"
    });
    if inspection
        .parent_element()
        .is_none_or(|p| p != inspection_host)
    {
        let _ = inspection_host.append_child(&inspection);
    }
    let browser = s
        .upload
        .as_ref()
        .is_some_and(|config| config["browser"] == true);
    let (storage_action, reason, storage_target) = storage::upload_state();
    let selected = input("contentfile").files().and_then(|f| f.get(0));
    let current = reference().unwrap_or_default();
    let assets = &s.assets;
    let active_label = assets.active_label(&current, input("contentcollection").checked());
    text("active-content", &active_label);
    journey::hidden("editor-asset", current.is_empty());
    let typed = value("reference-entry");
    let is_name =
        !typed.is_empty() && !typed.contains("://") && typed.contains('.') && !typed.contains('/');
    text(
        "reference-help",
        if is_name {
            "This looks like a filename. Choose Local file to select it from your device."
        } else {
            "Paste the 64 hexadecimal digits of a Swarm reference."
        },
    );
    text("review-asset", &active_label);
    let reselect = assets.pending.is_some() && selected.is_none();
    let previous = !assets.file_reference.is_empty()
        && (assets.file_reference != current || input("contentcollection").checked());
    let recovering = selected.is_some() && assets.recovery != assets::LocalRecovery::None;
    let upload = selected.is_some()
        && (assets.recovery == assets::LocalRecovery::Retry
            || assets.pending.is_some() && assets.recovery == assets::LocalRecovery::None);
    let in_file = browser && !s.journey.reference_route && upload;
    if in_file {
        if let Some(file) = &selected {
            text("storage-file-name", &file.name());
        }
    }
    journey::hidden("content-upload-actions", !upload);
    let sending = if browser {
        matches!(storage_action.as_str(), "upload" | "retry")
    } else {
        s.upload.is_some() && !s.content.bee_check
    };
    let needs_inspection = upload && s.content.needs_inspection();
    journey::hidden(
        "local-inspection",
        !upload || s.content.local.is_none() || (!needs_inspection && !input("localack").checked()),
    );
    text(
        "local-confirmation",
        if area("description").value().trim().is_empty() {
            "I inspected this local file before making it public."
        } else {
            "I inspected this local file and the description matches it."
        },
    );
    text(
        "active-confirmation",
        if s.content.inspected_locally {
            "The description matches the file I inspected."
        } else {
            "I inspected this exact content and the description matches it."
        },
    );
    journey::hidden("use-saved-file", !previous && !recovering);
    text(
        "use-saved-file",
        &format!(
            "Check saved Swarm copy · {}",
            if recovering && assets.pending.is_some() {
                &assets.pending.as_ref().unwrap().name
            } else if assets.file_name.is_empty() {
                "Swarm copy"
            } else {
                &assets.file_name
            }
        ),
    );
    journey::hidden("keep-content", !assets.replacing() && !recovering);
    journey::hidden("entry-external-label", cfg!(feature = "isolated-publisher"));
    text(
        "keep-content",
        if current.is_empty() {
            "Clear selection"
        } else {
            "Keep current content"
        },
    );
    journey::hidden(
        "entry-collection-label",
        cfg!(feature = "isolated-publisher"),
    );
    text(
        "use-reference",
        if input("entry-collection").checked() || input("entry-external").checked() {
            "Prepare external inspection"
        } else {
            "Verify & use reference"
        },
    );
    let pending = if recovering && assets.recovery == assets::LocalRecovery::Retry {
        "Your matching local file is kept. Retry the read or explicitly upload the same bytes."
            .into()
    } else if recovering {
        "Matching local file selected. Check the saved copy before uploading again.".into()
    } else if reselect {
        format!(
            "Reselect {} from your device. The draft does not contain local file bytes.",
            assets.pending.as_ref().unwrap().name
        )
    } else if let Some(file) = &assets.pending {
        if current.is_empty() && !s.journey.reference_route {
            String::new()
        } else if current.is_empty() {
            format!("Local selection kept · {}", file.name)
        } else {
            format!(
                "Pending file · {}. Your active content stays until verification.",
                file.name
            )
        }
    } else if assets.editing_link {
        if current.is_empty() {
            "Verify this address to use it.".into()
        } else {
            "The entered address is not active yet.".into()
        }
    } else if !s.journey.reference_route && !assets.link.is_empty() && assets.link != current {
        "Your alternate Swarm reference is saved.".into()
    } else {
        String::new()
    };
    text("inactive-source", &pending);
    text(
        "review-replacement",
        if assets.replacing() {
            "A replacement is pending. Finish it or keep the current content in the editor."
        } else {
            ""
        },
    );

    let tag = if browser { "true" } else { "false" };
    if el("content-upload-actions")
        .get_attribute("data-browser-storage")
        .as_deref()
        != Some(tag)
    {
        el("content-upload-actions")
            .set_attribute("data-browser-storage", tag)
            .unwrap();
    }
    journey::hidden("content-storage-inline", !in_file);
    journey::hidden(
        "isolated-collection",
        !cfg!(feature = "isolated-publisher") || !input("contentcollection").checked(),
    );
    let tools = el("inspection-tools");
    let host = el(if s.content.candidate.is_some() {
        "external-candidate"
    } else {
        "active-inspection-tools"
    });
    if tools.parent_element().is_none_or(|p| p != host) {
        let _ = host.append_child(&tools);
    }
    journey::hidden("inspection-tools", cfg!(feature = "isolated-publisher"));
    journey::hidden("isolated-limit", !cfg!(feature = "isolated-publisher"));
    journey::hidden("standalone-limit", cfg!(feature = "isolated-publisher"));

    journey::hidden("own-bee-setup", browser);
    if let Some(panel) = doc().get_element_by_id("browser-storage") {
        let host = el(if in_file && s.journey.view == journey::View::Editor {
            "content-storage-inline"
        } else if browser && s.journey.view == journey::View::Review {
            "review-storage"
        } else {
            "account-storage"
        });
        if panel.parent_element().is_none_or(|p| p != host) {
            let _ = host.append_child(&panel);
        }
        text(
            "postage-resume",
            if s.journey.view == journey::View::Review {
                "Back to description"
            } else {
                match storage_action.as_str() {
                    "upload" | "retry" => "Return to upload",
                    "verify" => "Return to check previous upload",
                    _ => "Back to selected file",
                }
            },
        );
    }
    let wallet_host = if s.journey.view == journey::View::Review {
        el("review-wallet-slot")
    } else if in_file && s.journey.view == journey::View::Editor {
        doc()
            .get_element_by_id("postage-wallet-slot")
            .unwrap_or_else(|| el("source-wallet-slot"))
    } else {
        el("source-wallet-slot")
    };
    let wallet = el("publishing-wallet");
    if wallet.parent_element().is_none_or(|p| p != wallet_host) {
        let _ = wallet_host.append_child(&wallet);
    }
    journey::hidden("uploadcontent", browser && storage_action == "uploaded");
    text(
        "uploadcontent",
        if !browser {
            if s.content.bee_check {
                "Check previous upload"
            } else {
                "Upload content"
            }
        } else {
            match storage_action.as_str() {
                "setup" => storage::setup_label(&storage_target),
                "unlock" => "Unlock storage",
                "payment" => "Check storage payment",
                "retry-check" => "Retry storage check",
                "verify" => "Check previous upload",
                "retry" => "Retry upload with saved stamps",
                "upload" => "Upload content",
                "invalid" => "Choose a smaller file",
                _ => "Checking storage…",
            }
        },
    );
    text(
        "upload-prerequisite",
        if sending && needs_inspection {
            "Confirm your inspection above before uploading."
        } else if browser {
            &reason
        } else if s.upload.is_none() {
            "Apply your upload connection before uploading."
        } else if s.content.bee_check {
            "Check the previous upload. This reads the saved reference without sending the file again."
        } else {
            "Upload is public and uses your selected Bee connection."
        },
    );
    let has_ref = reference().is_ok();
    let external = external_confirmed(&s.content);
    let accessible = s.content.checked.is_some() || external;
    journey::hidden(
        "checked-preview",
        s.content.preview_url.is_none() || s.content.mismatch,
    );
    journey::hidden("downloadcontent", s.content.checked.is_none());
    journey::hidden(
        "checkcontent",
        s.content.checked.is_some() || input("contentcollection").checked(),
    );

    text(
        "content-ack-help",
        if s.content.mismatch {
            "The bytes did not match this reference. Correct the reference or access settings and verify again."
        } else if !has_ref {
            "Upload your file or enter its existing reference first."
        } else if cfg!(feature = "isolated-publisher") && input("contentcollection").checked() {
            "This is a collection. Inspect it in standalone Publisher or select a raw file."
        } else if !accessible && input("contentcollection").checked() {
            "This collection must be inspected through the separate viewer. Changing this option is not a verification step."
        } else if !accessible {
            "Verify the saved raw content to enable acknowledgment. This reads existing bytes; it does not upload or buy storage."
        } else if external && input("contentack").checked() {
            "External inspection acknowledged by you. Publisher has not authenticated the bytes."
        } else if external {
            "You confirmed external inspection. Check the description before acknowledging."
        } else if s.content.inspected_locally && area("description").value().trim().is_empty() {
            "File verified. Add a description and confirm it matches."
        } else if area("description").value().trim().is_empty() {
            "Inspect this content, then add its description before confirming they match."
        } else if !input("contentack").checked() {
            s.content
                .ack_reason
                .unwrap_or("Compare the preview or downloaded file with your description.")
        } else {
            "Exact content and current description acknowledged."
        },
    );
    if cfg!(feature = "isolated-publisher") {
        text(
            "connect",
            if s.account.is_some() {
                "Refresh Chiado account"
            } else {
                "Connect MetaMask on Chiado"
            },
        );
        journey::hidden("wallet-picker", true);
        journey::hidden("picker-label", true);
        if doc().get_element_by_id("postage-return").is_some() {
            journey::hidden("postage-return", true);
        }
    } else if let Some(button) = doc().get_element_by_id("postage-return") {
        let target = if s.journey.view == journey::View::Review {
            el("review-wallet-slot")
        } else {
            doc().get_element_by_id("browser-storage").unwrap()
        };
        if button.parent_element().is_none_or(|p| p != target) {
            let _ = target.append_child(&button);
        }
        if s.journey.view == journey::View::Review {
            journey::hidden(
                "postage-return",
                s.wallet_chain.is_none_or(|chain| {
                    s.profile
                        .as_ref()
                        .is_none_or(|p| p.deployment.chain_id == chain)
                }),
            );
            text("postage-return", "Switch selected wallet to Chiado");
            if let Some(status) = doc().get_element_by_id("postage-network-status") {
                if status.parent_element().is_none_or(|p| p != target) {
                    let _ = target.append_child(&status);
                }
            }
            journey::hidden("postage-network-status", s.account.is_some());
        } else if let Some(status) = doc().get_element_by_id("postage-network-status") {
            journey::hidden("postage-network-status", false);
            if let Some(wallet) = doc().get_element_by_id("postage-wallet") {
                let parent = wallet.parent_element().unwrap();
                if status.parent_element().is_none_or(|p| p != parent) {
                    let _ = parent.insert_before(&status, wallet.next_sibling().as_ref());
                }
            }
        }
    }
    journey::hidden(
        "publishing-wallet",
        s.journey.view == journey::View::Review && s.account.is_some()
            || cfg!(feature = "isolated-publisher") && s.journey.view == journey::View::Editor,
    );
    journey::hidden(
        "readfunds",
        s.journey.view == journey::View::Review
            || in_file && s.journey.view == journey::View::Editor,
    );
    journey::hidden("wallet-capability", wallet::provider().is_ok());
    for (id, on) in [
        (
            "uploadcontent",
            s.profile.is_some()
                && !(sending && needs_inspection)
                && s.upload.is_some()
                && (!browser
                    || !["wait", "invalid", "uploaded"].contains(&storage_action.as_str()))
                && selected
                    .as_ref()
                    .is_some_and(|f| f.size() <= swarm_core::review::MAX_REVIEW_BYTES as f64),
        ),
        (
            "checkcontent",
            s.profile.is_some() && has_ref && !input("contentcollection").checked(),
        ),
        ("downloadcontent", s.content.checked.is_some()),
        (
            "contentack",
            accessible && !s.content.mismatch && !area("description").value().trim().is_empty(),
        ),
    ] {
        if on && (!s.busy || id == "downloadcontent") {
            el(id).remove_attribute("disabled").unwrap();
        } else {
            el(id).set_attribute("disabled", "").unwrap();
        }
    }
    let target = viewer_target(&s.content);
    let requested = target
        .as_ref()
        .is_ok_and(|(_, key)| s.content.requested.as_ref() == Some(key));
    let candidate = s.content.candidate.as_ref();
    let blocked = s.content.mismatch && candidate.is_none_or(|(address, _)| address == &current);
    journey::hidden("accept-external", !requested || blocked);
    text(
        "accept-external",
        if candidate.is_some() {
            "I inspected this content · Use it"
        } else {
            "I inspected this content"
        },
    );
    text(
        "viewer-status",
        if blocked {
            "A byte mismatch cannot be overridden by external inspection."
        } else if requested {
            "Viewer requested. Publisher cannot tell whether it loaded. Confirm only if you inspected the exact content."
        } else if candidate.is_some() {
            "Pending replacement. If the viewer fails, retry or keep your current content."
        } else {
            ""
        },
    );
    if let Ok((url, _)) = target {
        el("contentviewer").set_attribute("href", &url).unwrap();
        text("content-view-address", &url);
    } else {
        el("contentviewer").remove_attribute("href").unwrap();
        text(
            "content-view-address",
            "Use a valid reference and a gateway on a different origin.",
        );
    }
}
pub(super) fn help(code: &str) -> String {
    let text=match code {
        "BEE_RECOVERY_REQUIRED"=>"Cannot save the upload recovery reference in this browser. Nothing was sent. Allow local storage before trying again.",
        "LOCAL_INSPECTION_REQUIRED"=>"Inspect the selected file before making it public. Nothing was sent.",
        "LOCAL_COPY_AVAILABLE"=>"Could not read the saved copy. Your local file is still selected. Retry the check or explicitly upload it using prepaid storage.",
        "RESELECT_CONTENT"=>"The selected file changed. Choose the intended file again before uploading.",
        "FILE_SIZE_LIMIT"|"RESOURCE_TOO_LARGE" if cfg!(feature="isolated-publisher")=>"This viewer checks raw files up to 256 KiB. Use standalone Publisher for external inspection.",
        "FILE_SIZE_LIMIT"|"RESOURCE_TOO_LARGE"=>"The built-in raw-file uploader and byte checker accept at most 256 KiB. Use the linked Swarm upload workflow for a larger file or collection, then paste its reference and inspect it through a separate gateway. This application has not authenticated those larger content bytes.",
        "CONTENT_FILE_REQUIRED"=>"Choose the local file you intend to publish. Selecting a file alone does not upload it.",
        "CONTENT_REFERENCE_MISMATCH"=>"The fetched bytes do not match this reference. Content acknowledgement is blocked. Correct the reference or Bee settings and check again; do not treat these bytes as the intended content.",
        "COLLECTION_VIEWER_REQUIRED"=>"The byte checker only checks raw references. For a file or collection uploaded through /bzz, use the separate viewer and inspect its root/default document. No inner collection path is selected by this form.",
        "SEPARATE_CONTENT_ORIGIN_REQUIRED"=>"Use a gateway with a different origin from this publisher before opening content. Active content must not share the publisher's origin.",
        "CONTENT_BYTES_REQUIRED"=>"Check raw content bytes or complete a verified raw upload before downloading a checked copy.",
        "CONTENT_INSPECTION_REQUIRED"=>"Inspect the current content using a checked copy, original uploaded file or separate viewer, then acknowledge it. Changes to reference, gateway or access settings clear this step.",
        "BROWSER_STORAGE_ACTION_REQUIRED"=>"Storage controls are unavailable. Keep the file and draft, then reload. No automatic purchase or retry was made.",
        "CONTENT_ENDPOINT_REQUIRED"=>"Apply your Bee settings or enter the separate content gateway before checking a raw reference.",
        _=>"The content action did not complete. Keep your existing reference and text. Check the selected file, reference and Bee/gateway settings before trying again.",
    };
    format!("{text}\nDetails: {code}")
}
