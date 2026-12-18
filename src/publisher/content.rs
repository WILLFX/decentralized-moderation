//! Explicit public content upload/readback and separate-origin inspection.
use super::*;
const INSPECTION_UNCHECKED: &str =
    "Content inspection has not been checked for this reference and access context.";
#[derive(Default)]
pub(super) struct ContentState {
    pub checked: Option<(String, Vec<u8>)>,
    pub viewed: Option<String>,
    pub mismatch: bool,
    acknowledged: Option<String>,
    ack_reason: Option<&'static str>,
    preview_url: Option<String>,
}
impl ContentState {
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
            mismatch: true,
            ..Self::default()
        };
        true
    }
}
pub(super) fn clear(a: &Rc<RefCell<App>>) {
    if let Some(url) = a.borrow_mut().content.preview_url.take() {
        let _ = web_sys::Url::revoke_object_url(&url);
    }
    el("checked-image").remove_attribute("src").unwrap();
    journey::hidden("checked-preview", true);
    a.borrow_mut().content = ContentState::default();
    a.borrow_mut().content.ack_reason = Some("Content or access settings changed. Verify this exact content before acknowledging; this does not require uploading again.");
    input("contentack").set_checked(false);
    text("content-feedback", INSPECTION_UNCHECKED);
}
pub(super) fn description_changed(a: &Rc<RefCell<App>>) {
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
    let Some((mime, _)) = raster_type(bytes) else {
        return Ok(());
    };
    let parts = js_sys::Array::new();
    parts.push(&js_sys::Uint8Array::from(bytes.as_slice()));
    let options = web_sys::BlobPropertyBag::new();
    options.set_type(mime);
    let blob = web_sys::Blob::new_with_u8_array_sequence_and_options(&parts, &options)
        .map_err(|_| "EXPORT_FAILED")?;
    let url = web_sys::Url::create_object_url_with_blob(&blob).map_err(|_| "EXPORT_FAILED")?;
    drop(s);
    el("checked-image").set_attribute("src", &url).unwrap();
    a.borrow_mut().content.preview_url = Some(url);
    journey::hidden("checked-preview", false);
    Ok(())
}
fn reference() -> Result<String> {
    swarm_core::publisher::normalize_reference(&value("reference")).map_err(|e| e.0)
}
fn viewer() -> Result<(String, String)> {
    let r = reference()?;
    let path = if input("contentcollection").checked() {
        "bzz"
    } else {
        "bytes"
    };
    let origin = crate::browser::application_origin()?;
    let url = swarm_core::review::separate_content_url(&value("contentgateway"), path, &r, &origin)
        .map_err(|e| e.0)?;
    Ok((url.clone(), format!("{r}|{path}|{url}")))
}
pub(super) fn ready(a: &Rc<RefCell<App>>) -> bool {
    let Ok(r) = reference() else { return false };
    let s = a.borrow();
    !s.content.mismatch
        && input("contentack").checked()
        && s.content.acknowledged.as_deref() == Some(authoring::inspection_identity().as_str())
        && (s
            .content
            .checked
            .as_ref()
            .is_some_and(|(saved, _)| *saved == r && !input("contentcollection").checked())
            || viewer().is_ok_and(|(_, key)| s.content.viewed.as_deref() == Some(&key)))
}
pub(super) fn require(a: &Rc<RefCell<App>>) -> Result<()> {
    if ready(a) {
        Ok(())
    } else {
        Err("CONTENT_INSPECTION_REQUIRED")
    }
}
pub(super) fn selected(a: &Rc<RefCell<App>>) -> String {
    clear(a);
    invalidate_review(a);
    let info = input("contentfile")
        .files()
        .and_then(|f| f.get(0))
        .map(|f| {
            format!(
                "Selected file: {} ({} bytes) · {}",
                f.name(),
                f.size(),
                f.type_()
            )
        })
        .unwrap_or_else(|| "No local content file selected.".into());
    text("content-file-note", &info);
    if !a.borrow().format_chosen {
        if let Some(file) = input("contentfile").files().and_then(|f| f.get(0)) {
            let mime = file.type_().to_ascii_lowercase();
            if mime.contains('/') && mime.len() <= 255 {
                input("contenttype").set_value(&mime);
                text("format-help", "Suggested from the file's browser-declared type. Confirm this is the correct format; it is not independent format authentication.");
                authoring::save_tab(a);
            }
        }
    }
    if a.borrow().format_chosen {
        if let Some(file) = input("contentfile").files().and_then(|f| f.get(0)) {
            if !file.type_().is_empty() && file.type_() != value("contenttype") {
                text("format-help",&format!("The file declares {}. Your chosen format is kept; confirm which describes the content.",file.type_()));
            }
        }
    }
    validation::field("contentfile", None);
    INSPECTION_UNCHECKED.into()
}
pub(super) fn apply_bee(a: &Rc<RefCell<App>>) -> Result<String> {
    if a.borrow().profile.is_none() {
        return Err("PROFILE_REQUIRED");
    }
    clear(a);
    invalidate_review(a);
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
    let message = "Local Bee upload settings applied. They do not change the deployment pins. Check or upload your content again; access credentials remain in memory and are excluded from draft files.";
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
    let checking = config["browser"] == true && storage::upload_state().0 == "verify";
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
    text(
        "content-feedback",
        &if checking {
            format!("Checking the earlier upload at {expected}. No new content is being sent.")
        } else {
            format!("Uploading the selected file as public raw bytes. Expected reference: {expected}. An interrupted response may still have published bytes; no automatic retry is made.")
        },
    );
    let result = if checking {
        io::verify_upload(&config, &bytes, &expected).await
    } else {
        io::upload_bytes(&config, &bytes, &expected).await
    };
    if let Err(code) = result {
        active(a, epoch)?;
        if code == "BROWSER_UPLOAD_NOT_SENT" {
            let (_, reason, _) = storage::upload_state();
            let message = format!(
                "{reason} The current reference is unchanged. Expected file reference: {expected}."
            );
            text("content-feedback", &message);
            return Err(ActionFailure {
                code,
                message: Some(message),
            });
        }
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
        let inspection = if invalidated {
            " Earlier inspection and metadata readiness for this reference were cleared. Correct the bytes or access settings and check again before acknowledging."
        } else {
            ""
        };
        let message = format!("The upload/readback did not verify. The current reference has been kept. Expected file reference: {expected}. The server may already have stored data; inspect it before retrying.{inspection} Details: {code}");
        text("content-feedback", &message);
        return Err(ActionFailure {
            code: "CONTENT_UPLOAD_UNVERIFIED",
            message: Some(message),
        });
    }
    active(a, epoch)?;
    invalidate_review(a);
    clear(a);
    input("reference").set_value(&expected);
    input("contentcollection").set_checked(false);
    a.borrow_mut().content.checked = Some((expected.clone(), bytes));
    show_checked(a)?;
    authoring::save_tab(a);
    validation::refresh(a);
    let message = "Uploaded to Swarm. Exact readback verified. Inspect the checked image or file and complete its description. No moderation case was submitted.".to_owned();
    text("content-feedback", &message);
    Ok(message)
}
pub(super) async fn check(a: &Rc<RefCell<App>>) -> Result<String> {
    if input("contentcollection").checked() {
        return Err("COLLECTION_VIEWER_REQUIRED");
    }
    let r = reference()?;
    let previous_ack = if ready(a) {
        a.borrow().content.acknowledged.clone()
    } else {
        None
    };
    let epoch = a.borrow().epoch;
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
    input("contentack").set_checked(false);
    a.borrow_mut().content.checked = None;
    a.borrow_mut().content.acknowledged = None;
    if let Some(url) = a.borrow_mut().content.preview_url.take() {
        let _ = web_sys::Url::revoke_object_url(&url);
    }
    el("checked-image").remove_attribute("src").unwrap();
    journey::hidden("checked-preview", true);
    let bytes = if let Some(profile) = browser_profile {
        let weak = Rc::downgrade(a);
        let expected = r.clone();
        crate::browser::transport::read_swarm_resource(
            &profile,
            &r,
            move || {
                weak.upgrade()
                    .is_some_and(|app| active(&app, epoch).is_ok())
                    && reference().ok().as_ref() == Some(&expected)
            },
            |message| text("content-feedback", &message),
        )
        .await?
    } else {
        io::content_bytes(&config.ok_or("CONTENT_ENDPOINT_REQUIRED")?, &r).await?
    };
    active(a, epoch)?;
    if swarm_core::review::verify_reference(&bytes, &r).is_err() {
        a.borrow_mut().content.mismatch = true;
        return Err("CONTENT_REFERENCE_MISMATCH");
    }
    a.borrow_mut().content.mismatch = false;
    a.borrow_mut().content.checked = Some((r, bytes));
    if previous_ack.as_deref() == Some(authoring::inspection_identity().as_str()) {
        a.borrow_mut().content.acknowledged = previous_ack;
        input("contentack").set_checked(true);
    }
    show_checked(a)?;
    let message = "Raw content bytes match this reference. That authenticates bytes, not their safety or your metadata's honesty. Inspect a downloaded copy or the separate viewer before acknowledging.";
    text("content-feedback", message);
    Ok(message.into())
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
    text("content-feedback", message);
    Ok(message.into())
}
pub(super) fn bind(a: &Rc<RefCell<App>>) -> std::result::Result<(), JsValue> {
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
    let next = Closure::<dyn FnMut(web_sys::Event)>::new(move |e: web_sys::Event| {
        e.prevent_default();
        let _ = input("title").focus();
    });
    el("content-next").add_event_listener_with_callback("click", next.as_ref().unchecked_ref())?;
    next.forget();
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
        match viewer() {
            Ok((url, key)) => {
                el("contentviewer").set_attribute("href", &url).unwrap();
                state.borrow_mut().content.viewed = Some(key);
                input("contentack").set_checked(false);
                text("content-feedback","A separate content view was requested for the exact displayed reference. This does not authenticate all file/collection bytes inside the publisher. Inspect what opens, then acknowledge the content. If the browser blocked the view, open the displayed link explicitly.");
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
    let (storage_action, reason, _) = storage::upload_state();
    let selected = input("contentfile").files().and_then(|f| f.get(0));
    let in_file = browser && !s.journey.reference_route && selected.is_some();
    journey::hidden(
        "readfunds",
        in_file && s.journey.view == journey::View::Editor,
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
    if !in_file || el("content-storage-inline").has_attribute("open") {
        journey::hidden("content-storage-inline", !in_file);
    }
    journey::hidden("own-bee-setup", browser);
    if let Some(panel) = doc().get_element_by_id("browser-storage") {
        let host = el(if in_file && s.journey.view == journey::View::Editor {
            "content-storage-inline"
        } else {
            "setup-task"
        });
        if panel.parent_element().is_none_or(|p| p != host) {
            let _ = host.append_child(&panel);
        }
        if let Some(slot) = doc().get_element_by_id("postage-wallet-slot") {
            let wallet_host = if s.journey.view == journey::View::Review {
                el("review-wallet-slot")
            } else if in_file && s.journey.view == journey::View::Editor {
                slot
            } else {
                el("source-wallet-slot")
            };
            let wallet = el("publishing-wallet");
            if wallet.parent_element().is_none_or(|p| p != wallet_host) {
                let _ = wallet_host.append_child(&wallet);
            }
        }
    }
    journey::hidden("uploadcontent", browser && storage_action == "uploaded");
    text(
        "uploadcontent",
        if !browser {
            "Upload content"
        } else {
            match storage_action.as_str() {
                "setup" => "Set up storage",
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
        if browser {
            &reason
        } else if s.upload.is_none() {
            "Apply your upload connection before uploading."
        } else {
            "Upload is public and uses your selected Bee connection."
        },
    );
    let has_ref = reference().is_ok();
    let accessible = s.content.checked.is_some()
        || viewer().is_ok_and(|(_, key)| s.content.viewed.as_deref() == Some(&key));
    journey::hidden(
        "checked-preview",
        s.content.preview_url.is_none() || s.content.mismatch,
    );
    journey::hidden("downloadcontent", s.content.checked.is_none());
    journey::hidden(
        "checkcontent",
        s.content.checked.is_some() || input("contentcollection").checked(),
    );
    journey::hidden(
        "content-next",
        !accessible || s.journey.view != journey::View::Editor,
    );
    text(
        "content-ack-help",
        if s.content.mismatch {
            "The bytes did not match this reference. Correct the reference or access settings and verify again."
        } else if !has_ref {
            "Upload your file or enter its existing reference first."
        } else if !accessible && input("contentcollection").checked() {
            "This collection must be inspected through the separate viewer. Changing this option is not a verification step."
        } else if !accessible {
            "Verify the saved raw content to enable acknowledgment. This reads existing bytes; it does not upload or buy storage."
        } else if area("description").value().trim().is_empty() {
            "Inspect this content, then add its description before confirming they match."
        } else if !input("contentack").checked() {
            s.content.ack_reason.unwrap_or("Inspect the verified image or downloaded file, then confirm that this description matches it.")
        } else {
            "Exact content and current description acknowledged."
        },
    );
    if let Some(button) = doc().get_element_by_id("postage-return") {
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
        s.journey.view == journey::View::Review && s.account.is_some(),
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
        if on && !s.busy {
            el(id).remove_attribute("disabled").unwrap();
        } else {
            el(id).set_attribute("disabled", "").unwrap();
        }
    }
    if let Ok((url, _)) = viewer() {
        el("contentviewer").set_attribute("href", &url).unwrap();
        text("content-view-address", &url);
    } else {
        el("contentviewer").remove_attribute("href").unwrap();
        text("content-view-address","Choose a valid content reference and a gateway on a different origin from this application.");
    }
}
pub(super) fn help(code: &str) -> String {
    let text=match code {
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
