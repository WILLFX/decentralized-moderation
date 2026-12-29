//! Unreviewed text belongs to the browser/file, not to a wallet or transaction intent.
use super::*;

const KEY: &str = "swarm-publisher-authoring-v1";
const LIMIT: usize = 512 * 1024;
const FIELDS: &[&str] = &[
    "reference",
    "entrytype",
    "title",
    "description",
    "topics",
    "language",
    "contenttype",
    "source",
];

fn capture() -> Value {
    let mut fields = serde_json::Map::new();
    for id in FIELDS {
        fields.insert(
            (*id).into(),
            json!(if ["description", "topics"].contains(id) {
                area(id).value()
            } else {
                value(id)
            }),
        );
    }
    Value::Object(fields)
}
pub(super) fn inspection_identity() -> String {
    capture().to_string()
}
pub(super) fn local_identity(reference: &str) -> String {
    let mut fields = capture();
    fields["reference"] = Value::String(reference.to_owned());
    fields.to_string()
}
fn fill(fields: &Value) {
    for id in FIELDS {
        let text = fields[*id].as_str().unwrap_or("");
        if ["description", "topics"].contains(id) {
            area(id).set_value(text);
        } else if *id == "entrytype" {
            validation::restore_category(text);
        } else {
            input(id).set_value(text);
        }
    }
}
// Draft routing is presentation data only. Never restore an inspection or permission.
fn snapshot(a: &Rc<RefCell<App>>) -> Result<String> {
    let s = a.borrow();
    let raw = json!({
        "format":"swarm-publication-authoring","version":3,"fields":capture(),
        "referenceRoute":s.journey.reference_route,
        "collection":input("contentcollection").checked(),
        "assets":s.assets
    })
    .to_string();
    if raw.len() > LIMIT {
        return Err("AUTHORING_SIZE_LIMIT");
    }
    Ok(raw)
}

fn restore(a: &Rc<RefCell<App>>, raw: &str) -> Result<()> {
    if raw.len() > LIMIT {
        return Err("AUTHORING_SIZE_LIMIT");
    }
    let file: Value = serde_json::from_str(raw).map_err(|_| "INVALID_AUTHORING_FILE")?;
    let invalid = "INVALID_AUTHORING_FILE";
    let (fields, route, collection, assets) =
        if file["format"] == "swarm-publication-authoring" && file["version"] == 3 {
            if file.as_object().ok_or(invalid)?.len() != 6 {
                return Err(invalid);
            }
            encode(&file["fields"])?;
            let assets: assets::Assets =
                serde_json::from_value(file["assets"].clone()).map_err(|_| invalid)?;
            for reference in [
                Some(&assets.file_reference),
                assets.pending.as_ref().map(|f| &f.reference),
            ]
            .into_iter()
            .flatten()
            {
                if !reference.is_empty()
                    && swarm_core::publisher::normalize_reference(reference).is_err()
                {
                    return Err(invalid);
                }
            }
            (
                file["fields"].clone(),
                file["referenceRoute"].as_bool().ok_or(invalid)?,
                file["collection"].as_bool().ok_or(invalid)?,
                assets,
            )
        } else if file["format"] == "swarm-publication-authoring" && file["version"] == 2 {
            if file.as_object().ok_or(invalid)?.len() != 6 {
                return Err(invalid);
            }
            encode(&file["fields"])?;
            let route = file["referenceRoute"].as_bool().ok_or(invalid)?;
            let collection = file["collection"].as_bool().ok_or(invalid)?;
            let other: (String, bool) =
                serde_json::from_value(file["alternative"].clone()).map_err(|_| invalid)?;
            let local = if route {
                other.0.as_str()
            } else {
                file["fields"]["reference"].as_str().ok_or(invalid)?
            };
            if !local.is_empty() && swarm_core::publisher::normalize_reference(local).is_err() {
                return Err(invalid);
            }
            let (link, link_collection) = if route {
                (
                    file["fields"]["reference"]
                        .as_str()
                        .unwrap_or("")
                        .to_owned(),
                    collection,
                )
            } else {
                other.clone()
            };
            (
                file["fields"].clone(),
                route,
                collection,
                assets::Assets {
                    file_reference: local.into(),
                    link,
                    collection: link_collection,
                    ..Default::default()
                },
            )
        } else {
            let fields = parse(raw)?;
            let route = fields["reference"]
                .as_str()
                .is_some_and(|r| !r.trim().is_empty());
            let link = fields["reference"].as_str().unwrap_or("").to_owned();
            (
                fields,
                route,
                false,
                assets::Assets {
                    link,
                    ..Default::default()
                },
            )
        };
    content::clear(a);
    invalidate_review(a);
    input("contentfile").set_value("");
    input("contentcollection").set_checked(collection);
    fill(&fields);
    let mut s = a.borrow_mut();
    s.format_chosen = true;
    s.journey.reference_route = route;
    input("reference-entry").set_value(&assets.link);
    input("entry-external").set_checked(false);
    input("entry-collection")
        .set_checked(assets.collection && !cfg!(feature = "isolated-publisher"));
    s.assets = assets;
    text(
        "content-file-note",
        "Select a file from this device. Only its name and reference can be saved in a draft.",
    );
    Ok(())
}

pub(super) fn encode(fields: &Value) -> Result<String> {
    let object = fields.as_object().ok_or("INVALID_AUTHORING_FILE")?;
    if object.len() != FIELDS.len()
        || object
            .iter()
            .any(|(k, v)| !FIELDS.contains(&k.as_str()) || !v.is_string())
    {
        return Err("INVALID_AUTHORING_FILE");
    }
    let raw =
        json!({"format":"swarm-publication-authoring","version":1,"fields":fields}).to_string();
    if raw.len() > LIMIT {
        return Err("AUTHORING_SIZE_LIMIT");
    }
    Ok(raw)
}
pub(super) fn parse(raw: &str) -> Result<Value> {
    if raw.len() > LIMIT {
        return Err("AUTHORING_SIZE_LIMIT");
    }
    let file: Value = serde_json::from_str(raw).map_err(|_| "INVALID_AUTHORING_FILE")?;
    let object = file.as_object().ok_or("INVALID_AUTHORING_FILE")?;
    if file["version"] != 1 {
        return Err("INVALID_AUTHORING_FILE");
    }
    if file["format"] == "swarm-publication-authoring" {
        if object
            .keys()
            .any(|k| !["format", "version", "fields"].contains(&k.as_str()))
        {
            return Err("INVALID_AUTHORING_FILE");
        }
        encode(&file["fields"])?;
        return Ok(file["fields"].clone());
    }
    // Older complete metadata files may be reused as text in any context. No proof is restored.
    let envelope = object.contains_key("format");
    let allowed = if envelope {
        vec![
            "format",
            "version",
            "chainId",
            "contract",
            "publisher",
            "contentReference",
            "metaHash",
            "metadata",
        ]
    } else {
        vec!["version", "contentReference", "metadata"]
    };
    if object.keys().any(|k| !allowed.contains(&k.as_str()))
        || envelope && file["format"] != "swarm-publication-draft"
    {
        return Err("INVALID_AUTHORING_FILE");
    }
    let draft = create_draft(
        file["contentReference"]
            .as_str()
            .ok_or("INVALID_AUTHORING_FILE")?,
        &file["metadata"],
    )
    .map_err(|e| e.0)?;
    if envelope && file["metaHash"] != draft.meta_hash {
        return Err("INVALID_AUTHORING_FILE");
    }
    let m = &file["metadata"];
    let topics = m["topics"]
        .as_array()
        .ok_or("INVALID_AUTHORING_FILE")?
        .iter()
        .map(|v| v.as_str().ok_or("INVALID_AUTHORING_FILE"))
        .collect::<Result<Vec<_>>>()?
        .join("\n");
    Ok(
        json!({"reference":file["contentReference"],"entrytype":m["type"],"title":m["title"],"description":m["description"].as_str().unwrap_or(""),"topics":topics,"language":m["language"].as_str().unwrap_or(""),"contenttype":m["contentType"],"source":m["source"].as_str().unwrap_or("")}),
    )
}
#[cfg(not(feature = "isolated-publisher"))]
pub(super) fn storage() -> Result<web_sys::Storage> {
    web_sys::window()
        .ok_or("AUTHORING_STORAGE_UNAVAILABLE")?
        .local_storage()
        .map_err(|_| "AUTHORING_STORAGE_UNAVAILABLE")?
        .ok_or("AUTHORING_STORAGE_UNAVAILABLE")
}
#[cfg(feature = "isolated-publisher")]
pub(super) fn save_tab(a: &Rc<RefCell<App>>) {
    if a.borrow().authoring_storage_blocked {
        return;
    }
    let Ok(raw) = snapshot(a) else {
        text(
            "authoring-note",
            "Draft too large to save. Keep this tab open.",
        );
        return;
    };
    let state = a.clone();
    text("authoring-note", "Saving draft…");
    spawn_local(async move {
        if isolated::save(KEY, &raw).await.is_err() {
            state.borrow_mut().authoring_storage_blocked = true;
            text("authoring-note","Draft could not be saved safely. Export it before leaving. Another tab may have changed it.");
        } else if !state.borrow().authoring_storage_blocked && snapshot(&state).as_ref() == Ok(&raw)
        {
            text(
                "authoring-note",
                "Draft saved in this viewer. Export a copy for backup.",
            );
        }
    });
}
#[cfg(not(feature = "isolated-publisher"))]
pub(super) fn save_tab(a: &Rc<RefCell<App>>) {
    if a.borrow().authoring_storage_blocked {
        text("authoring-note","The browser's saved draft cannot be safely replaced. Your current edits are kept on screen but are not overwriting it. Export this draft before leaving or reconciling another tab's changes.");
        return;
    }
    let result = (|| -> Result<()> {
        let raw = snapshot(a)?;
        let store = storage()?;
        if store
            .get_item(KEY)
            .map_err(|_| "AUTHORING_STORAGE_UNAVAILABLE")?
            != a.borrow().authoring_saved
        {
            a.borrow_mut().authoring_storage_blocked = true;
            return Err("AUTHORING_CHANGED_IN_ANOTHER_TAB");
        }
        store
            .set_item(KEY, &raw)
            .map_err(|_| "AUTHORING_STORAGE_UNAVAILABLE")?;
        if store
            .get_item(KEY)
            .map_err(|_| "AUTHORING_STORAGE_UNAVAILABLE")?
            .as_deref()
            != Some(&raw)
        {
            return Err("AUTHORING_STORAGE_UNAVAILABLE");
        }
        a.borrow_mut().authoring_saved = Some(raw);
        Ok(())
    })();
    text(
        "authoring-note",
        if result.is_ok() {
            "Draft saved in this browser. Export a copy for another browser or as a backup."
        } else {
            "This tab could not save the latest text. Your entered values are still here. Save a draft file before leaving; the earlier tab copy has not been removed."
        },
    );
}
pub(super) fn restore_tab(a: &Rc<RefCell<App>>) {
    let result = (|| -> Result<Option<()>> {
        #[cfg(feature = "isolated-publisher")]
        let raw = isolated::read(KEY).map_err(|_| "AUTHORING_STORAGE_UNAVAILABLE")?;
        #[cfg(not(feature = "isolated-publisher"))]
        let raw = storage()?
            .get_item(KEY)
            .map_err(|_| "AUTHORING_STORAGE_UNAVAILABLE")?;
        a.borrow_mut().authoring_saved = raw.clone();
        #[cfg(not(feature = "isolated-publisher"))]
        let raw = raw.or_else(|| {
            web_sys::window()?
                .session_storage()
                .ok()??
                .get_item(KEY)
                .ok()?
        });
        raw.map(|raw| restore(a, &raw)).transpose()
    })();
    match result {
        Ok(Some(())) => {
            text("authoring-note","Draft restored. Verify the saved reference or reselect an unsent file. Unlock storage only for new uploads.");
            restore_upload(a, true);
        }
        Ok(None) => text(
            "authoring-note",
            "Drafts save text and references. Keep your original file.",
        ),
        Err(_) => {
            a.borrow_mut().authoring_storage_blocked = true;
            text("authoring-note","The saved tab draft is unavailable or unreadable. It has not been replaced. You can still type and save a draft file; no wallet is needed.");
        }
    }
}
pub(super) fn export(a: &Rc<RefCell<App>>) -> Result<()> {
    transfers::download("swarm-authoring-draft.json", &snapshot(a)?)?;
    text(
        "authoring-note",
        "Draft export requested. Keep the local file and encrypted storage backup separately.",
    );
    Ok(())
}
pub(super) async fn transfer(a: &Rc<RefCell<App>>, action: Action) -> Result<()> {
    if action == Action::ExportDraft {
        return export(a);
    }
    let file = input("draftfile")
        .files()
        .and_then(|f| f.get(0))
        .ok_or("FILE_REQUIRED")?;
    if !file.name().to_lowercase().ends_with(".json") || file.type_().starts_with("image/") {
        return Err("PUBLISHER_DRAFT_FILE_REQUIRED");
    }
    if file.size() > LIMIT as f64 {
        return Err("AUTHORING_SIZE_LIMIT");
    }
    let raw = JsFuture::from(file.text())
        .await
        .map_err(|_| "FILE_READ_FAILED")?
        .as_string()
        .ok_or("FILE_READ_FAILED")?;
    restore(a, &raw)?;
    text("draftfile-error", "");
    validation::refresh(a);
    save_tab(a);
    restore_upload(a, false);

    Ok(())
}

const UPLOAD_KEY: &str = "swarm-publisher-upload-resume-v1";

fn saved_upload() -> Option<Value> {
    #[cfg(feature = "isolated-publisher")]
    let raw = isolated::read(UPLOAD_KEY).ok()??;
    #[cfg(not(feature = "isolated-publisher"))]
    let raw = storage().ok()?.get_item(UPLOAD_KEY).ok()?.or_else(|| {
        web_sys::window()?
            .session_storage()
            .ok()??
            .get_item(UPLOAD_KEY)
            .ok()?
    })?;
    if raw.len() > LIMIT {
        return None;
    }
    serde_json::from_str(&raw).ok()
}
pub(super) fn previous_upload(draft: &Draft) -> bool {
    saved_upload().is_some_and(|v| {
        v["fields"] == capture()
            && v["reference"] == draft.content_hash
            && v["metadata"].as_str() == std::str::from_utf8(&draft.bytes).ok()
    })
}
pub(super) async fn remember_upload(draft: &Draft) {
    let result: Result<()> = async {
        let raw = json!({"fields":capture(),"reference":draft.content_hash,
            "metadata":String::from_utf8_lossy(&draft.bytes)})
        .to_string();
        if raw.len() > LIMIT {
            return Err("AUTHORING_SIZE_LIMIT");
        }
        #[cfg(feature = "isolated-publisher")]
        return isolated::save(UPLOAD_KEY, &raw)
            .await
            .map(|_| ())
            .map_err(|_| "AUTHORING_STORAGE_UNAVAILABLE");
        #[cfg(not(feature = "isolated-publisher"))]
        storage()?
            .set_item(UPLOAD_KEY, &raw)
            .map_err(|_| "AUTHORING_STORAGE_UNAVAILABLE")
    }
    .await;
    if result.is_err() {
        text("authoring-note", "Upload complete, but this tab could not save the resume information. Save your draft before leaving.");
    }
}
pub(super) fn restore_upload(a: &Rc<RefCell<App>>, navigate: bool) {
    let Some(v) = saved_upload().filter(|v| v["fields"] == capture()) else {
        return;
    };
    let Ok(draft) = current_draft() else {
        return;
    };
    if v["reference"] != draft.content_hash
        || v["metadata"].as_str() != std::str::from_utf8(&draft.bytes).ok()
    {
        return;
    }
    a.borrow_mut().draft = Some(draft);
    if navigate && !a.borrow().assets.replacing() {
        a.borrow_mut().journey.view = journey::View::Review;
    }
    text("authoring-note", "Resumed your uploaded listing. Reconnect to check payment. Content and review acknowledgements must be renewed; the saved upload will be checked without uploading it again.");
}

pub(super) fn current_draft() -> Result<Draft> {
    let mut metadata = authoring_metadata()?;
    // Preserve ECMAScript contextual Unicode lowercase (including final sigma).
    // Rust owns authoring and validation; the browser supplies its string semantics.
    let mut case_changes = Vec::new();
    if let Some(topics) = metadata["topics"].as_array_mut() {
        for topic in topics {
            let original = topic.as_str().ok_or("INVALID_TOPICS")?.to_owned();
            let lowered = js_sys::JsString::from(original.as_str())
                .normalize("NFC")
                .to_lower_case()
                .normalize("NFC")
                .as_string()
                .ok_or("INVALID_TOPICS")?;
            if original != lowered {
                case_changes.push(format!("{} → {}", original, lowered));
            }
            *topic = json!(lowered);
        }
    }
    let mut draft = create_draft(&value("reference"), &metadata).map_err(|e| e.0)?;
    draft.changes.extend(case_changes);
    Ok(draft)
}
