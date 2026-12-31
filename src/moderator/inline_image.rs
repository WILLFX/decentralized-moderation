//! Inspect raw Swarm files without loading active content into the app.
use super::*;
use journey::hidden;

#[derive(PartialEq)]
struct Selection {
    epoch: u64,
    owner: Option<(String, u64)>,
    deployment: DeploymentId,
    round: u8,
    phase: u8,
    deadline: u64,
    case: Uint256,
    reference: String,
    declared: String,
}

impl Selection {
    fn plain_text(&self) -> bool {
        let mut fields = self.declared.split(';');
        fields.next() == Some("text/plain")
            && fields
                .next()
                .is_none_or(|p| p.trim().eq_ignore_ascii_case("charset=utf-8"))
            && fields.next().is_none()
    }

    fn previewable(&self) -> bool {
        self.plain_text()
            || matches!(
                self.declared.as_str(),
                "image/png" | "image/jpeg" | "image/gif" | "image/webp"
            )
    }
}

thread_local! {
    static SELECTED: RefCell<Option<Rc<Selection>>> = const { RefCell::new(None) };
}

fn raster_mime(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        Some("image/jpeg")
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some("image/gif")
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        Some("image/webp")
    } else {
        None
    }
}

fn object_url(bytes: &[u8], mime: &str) -> Option<String> {
    let parts = Array::new();
    parts.push(&js_sys::Uint8Array::from(bytes));
    let options = web_sys::BlobPropertyBag::new();
    options.set_type(mime);
    let blob = web_sys::Blob::new_with_u8_array_sequence_and_options(&parts, &options).ok()?;
    web_sys::Url::create_object_url_with_blob(&blob).ok()
}

pub(super) fn clear() {
    SELECTED.with(|s| s.borrow_mut().take());
    for (id, attr) in [("submitted-image", "src"), ("submitted-download", "href")] {
        let node = element(id);
        hidden(id, true);
        if let Some(url) = node.get_attribute(attr) {
            let _ = node.remove_attribute(attr);
            let _ = web_sys::Url::revoke_object_url(&url);
        }
    }
    text("submitted-reference", "");
    text("submitted-image-status", "");
    hidden("submitted-check", true);
    let _ = element("submitted-download").remove_attribute("download");
    text("submitted-text", "");
    hidden("submitted-text", true);
    hidden("submitted-image-preview", true);
    let _ = element("submitted-image-preview").remove_attribute("aria-busy");
}

pub(super) fn install(app: &Rc<RefCell<App>>) {
    let app = app.clone();
    let check = Closure::<dyn FnMut()>::new(move || update(&app.borrow(), true));
    element("submitted-check")
        .add_event_listener_with_callback("click", check.as_ref().unchecked_ref())
        .unwrap();
    check.forget();
}

pub(super) fn render(app: &App) {
    update(app, false);
}

fn update(app: &App, requested: bool) {
    let c = &app.controls;
    let reading = c.reading.as_ref().filter(|r| {
        c.journey.view == journey::View::Case && r.profile.browser_swarm_network == Some(10)
    });
    let key = reading.map(|r| Selection {
        epoch: c.case_epoch.get(),
        owner: c.review_owner.clone(),
        deployment: deployment_id(&r.profile),
        round: r.case.case.challenges,
        phase: r.case.case.phase,
        deadline: r.case.case.phase_deadline,
        case: r.case.id,
        reference: r.case.case.content_hash.clone(),
        declared: r
            .review
            .as_ref()
            .and_then(|v| v.metadata.as_ref())
            .map(|m| m.content_type.clone())
            .unwrap_or_default(),
    });
    let same = SELECTED.with(|s| s.borrow().as_deref() == key.as_ref());
    if same && !requested {
        return;
    }
    clear();
    let (Some(key), Some(reading)) = (key, reading) else {
        return;
    };
    let key = Rc::new(key);
    SELECTED.with(|s| s.replace(Some(key.clone())));
    hidden("submitted-image-preview", false);
    text(
        "submitted-reference",
        key.reference.trim_start_matches("0x"),
    );
    if !key.previewable() && !(same && requested) {
        hidden("submitted-check", false);
        text("submitted-check", "Check file on Swarm");
        text(
            "submitted-image-status",
            "Check the file to download it for separate inspection. Raw files up to 256 KiB.",
        );
        return;
    }
    hidden("submitted-check", true);
    let _ = element("submitted-image-preview").set_attribute("aria-busy", "true");
    text(
        "submitted-image-status",
        "Checking the submitted file against its Swarm reference…",
    );

    let epoch = c.case_epoch.clone();
    let profile = reading.profile.clone();
    spawn_local(async move {
        let expected = key.clone();
        // A new attempt has a distinct identity even after leaving and reopening this case.
        let current = move || {
            epoch.get() == expected.epoch
                && SELECTED.with(|s| {
                    s.borrow()
                        .as_ref()
                        .is_some_and(|k| Rc::ptr_eq(k, &expected))
                })
        };
        // The browser Swarm branch verifies the full raw reference and caps reads at 256 KiB.
        let result = crate::browser::transport::read_swarm_resource(
            &profile,
            &key.reference,
            current.clone(),
            |_| {},
        )
        .await;
        if !current() {
            return;
        }
        let error = match result {
            Ok(bytes) if show_file(&bytes, &key) => return,
            Ok(_) => "Could not prepare the file. Retry or use the Swarm reference.",
            Err("SWARM_REFERENCE_MISMATCH") => "The bytes did not match this case's Swarm reference. No preview or download is available.",
            Err(_) => "Could not check this file (limit 256 KiB). Retry or use the Swarm reference. A failed read alone does not mean the file is gone.",
        };
        let _ = element("submitted-image-preview").remove_attribute("aria-busy");
        text("submitted-image-status", error);
        text("submitted-check", "Retry file");
        hidden("submitted-check", false);
    });
}

fn show_file(bytes: &[u8], key: &Selection) -> bool {
    // Never trust a publisher's filename or MIME type for a download. A matching
    // reference authenticates the bytes, not the safety of opening the file.
    let Some(file) = object_url(bytes, "application/octet-stream") else {
        return false;
    };
    let link = element("submitted-download").unchecked_into::<HtmlAnchorElement>();
    link.set_download(&format!(
        "swarm-{}.bin",
        key.reference.trim_start_matches("0x")
    ));
    link.set_href(&file);
    hidden("submitted-download", false);
    text("submitted-image-status", "Bytes match the Swarm reference. If the preview fails, inspect the download in a separate viewer. Never run it.");
    if let Some(mime) = raster_mime(bytes).filter(|mime| *mime == key.declared) {
        if let Some(url) = object_url(bytes, mime) {
            if element("submitted-image")
                .set_attribute("src", &url)
                .is_ok()
            {
                hidden("submitted-image", false);
                return true; // Position tracking clears aria-busy after image load or error.
            }
            let _ = web_sys::Url::revoke_object_url(&url);
        }
    }
    let _ = element("submitted-image-preview").remove_attribute("aria-busy");
    if key.plain_text() {
        if let Ok(plain) = std::str::from_utf8(bytes) {
            text("submitted-text", plain);
            hidden("submitted-text", false);
            return true;
        }
    }
    let message = if key.previewable() {
        "Bytes match the Swarm reference. Could not preview the declared format. Inspect the .bin file separately. Never run it."
    } else {
        "Bytes match the Swarm reference. Inspect the .bin file in a separate viewer. Never run it."
    };
    text("submitted-image-status", message);
    true
}
