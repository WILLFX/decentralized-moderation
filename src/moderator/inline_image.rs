//! Inline preview of the selected case's verified raster image.
use super::*;

#[derive(Default)]
struct Preview {
    key: Option<(u64, String, String)>,
    url: Option<String>,
}

thread_local! {
    static PREVIEW: RefCell<Preview> = RefCell::new(Preview::default());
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

pub(super) fn render(app: &App) {
    let selected = app.controls.reading.as_ref().and_then(|reading| {
        let metadata = reading.review.as_ref()?.metadata.as_ref()?;
        (app.controls.journey.view == journey::View::Case
            && reading.profile.browser_swarm_network == Some(10)
            && matches!(
                metadata.content_type.as_str(),
                "image/png" | "image/jpeg" | "image/gif" | "image/webp"
            ))
        .then(|| {
            (
                (
                    app.controls.case_epoch.get(),
                    reading.case.case.content_hash.clone(),
                    metadata.content_type.clone(),
                ),
                reading.profile.clone(),
            )
        })
    });

    let key = selected.as_ref().map(|(key, _)| key.clone());
    if !PREVIEW.with(|state| {
        let mut state = state.borrow_mut();
        if state.key == key {
            return false;
        }
        // A new read invalidates pending downloads. Already verified public
        // bytes remain usable for the exact same reference and raster type.
        if state.url.is_some() && state.key.as_ref().zip(key.as_ref())
            .is_some_and(|(old, new)| old.1 == new.1 && old.2 == new.2)
        {
            state.key = key;
            return false;
        }
        state.key = key;
        let image = element("submitted-image");
        let _ = image.set_attribute("hidden", "");
        let _ = image.remove_attribute("src");
        if let Some(url) = state.url.take() {
            let _ = web_sys::Url::revoke_object_url(&url);
        }
        true
    }) {
        return;
    }
    let panel = element("submitted-image-preview");
    let _ = panel.remove_attribute("aria-busy");
    let Some((key, profile)) = selected else {
        let _ = panel.set_attribute("hidden", "");
        return;
    };
    let _ = panel.remove_attribute("hidden");
    let _ = panel.set_attribute("aria-busy", "true");
    text(
        "submitted-image-status",
        "Loading the submitted photo from Swarm.",
    );

    spawn_local(async move {
        let expected = key.clone();
        let current = move || PREVIEW.with(|state| state.borrow().key.as_ref() == Some(&expected));
        let bytes = crate::browser::transport::read_swarm_resource(
            &profile,
            &key.1,
            current.clone(),
            |_| {},
        )
        .await;
        if !current() {
            return;
        }
        let url = bytes.ok().and_then(|bytes| {
            let mime = raster_mime(&bytes)?;
            if mime != key.2 {
                return None;
            }
            let parts = Array::new();
            parts.push(&js_sys::Uint8Array::from(bytes.as_slice()));
            let options = web_sys::BlobPropertyBag::new();
            options.set_type(mime);
            let blob =
                web_sys::Blob::new_with_u8_array_sequence_and_options(&parts, &options).ok()?;
            web_sys::Url::create_object_url_with_blob(&blob).ok()
        });
        if let Some(url) = url {
            let image = element("submitted-image");
            let _ = image.set_attribute("src", &url);
            let _ = image.remove_attribute("hidden");
            PREVIEW.with(|state| state.borrow_mut().url = Some(url));
            text(
                "submitted-image-status",
                "Photo bytes verified against this case.",
            );
        } else {
            let _ = panel.remove_attribute("aria-busy");
            text(
                "submitted-image-status",
                "The photo couldn't be shown here. You can still open the original content separately.",
            );
        }
    });
}
