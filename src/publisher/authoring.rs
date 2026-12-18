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
fn storage() -> Result<web_sys::Storage> {
    web_sys::window()
        .ok_or("AUTHORING_STORAGE_UNAVAILABLE")?
        .local_storage()
        .map_err(|_| "AUTHORING_STORAGE_UNAVAILABLE")?
        .ok_or("AUTHORING_STORAGE_UNAVAILABLE")
}
pub(super) fn save_tab(a: &Rc<RefCell<App>>) {
    if a.borrow().authoring_storage_blocked {
        text("authoring-note","The browser's saved draft cannot be safely replaced. Your current edits are kept on screen but are not overwriting it. Export this draft before leaving or reconciling another tab's changes.");
        return;
    }
    let result = (|| -> Result<()> {
        let raw = encode(&capture())?;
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
    let result = (|| -> Result<Option<Value>> {
        let raw = storage()?
            .get_item(KEY)
            .map_err(|_| "AUTHORING_STORAGE_UNAVAILABLE")?;
        a.borrow_mut().authoring_saved = raw.clone();
        let raw = raw.or_else(|| {
            web_sys::window()?
                .session_storage()
                .ok()??
                .get_item(KEY)
                .ok()?
        });
        raw.map(|raw| parse(&raw)).transpose()
    })();
    match result {
        Ok(Some(fields)) => {
            fill(&fields);
            a.borrow_mut().format_chosen = true;
            a.borrow_mut().journey.reference_route = !value("reference").trim().is_empty();
            save_tab(a);
            text("authoring-note","Draft and content reference restored. Wallet access and current verification are checked separately. The local file picker is not restored; reselect only if needed. Do not buy storage again just to resume.");
            restore_upload(a, true);
        }
        Ok(None) => text(
            "authoring-note",
            "Your draft is saved in this browser as you edit. Export is for backup or another browser.",
        ),
        Err(_) => {
            a.borrow_mut().authoring_storage_blocked = true;
            text("authoring-note","The saved tab draft is unavailable or unreadable. It has not been replaced. You can still type and save a draft file; no wallet is needed.");
        }
    }
}
pub(super) async fn transfer(a: &Rc<RefCell<App>>, action: Action) -> Result<()> {
    if action == Action::ExportDraft {
        transfers::download("swarm-authoring-draft.json", &encode(&capture())?)?;
        text("authoring-note","Draft file prepared with your text. Loading it requires fresh review and verification.");
        return Ok(());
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
    let fields = parse(&raw)?;
    content::clear(a);
    invalidate_review(a);
    fill(&fields);
    a.borrow_mut().format_chosen = true;
    a.borrow_mut().journey.reference_route = !value("reference").trim().is_empty();
    text("draftfile-error", "");
    validation::refresh(a);
    save_tab(a);

    Ok(())
}

const UPLOAD_KEY: &str = "swarm-publisher-upload-resume-v1";

fn saved_upload() -> Option<Value> {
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
pub(super) fn remember_upload(draft: &Draft) {
    let result = (|| -> Result<()> {
        let raw = json!({"fields":capture(),"reference":draft.content_hash,
            "metadata":String::from_utf8_lossy(&draft.bytes)})
        .to_string();
        if raw.len() > LIMIT {
            return Err("AUTHORING_SIZE_LIMIT");
        }
        storage()?
            .set_item(UPLOAD_KEY, &raw)
            .map_err(|_| "AUTHORING_STORAGE_UNAVAILABLE")
    })();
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
    if navigate {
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
