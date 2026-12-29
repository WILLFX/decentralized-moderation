//! Field errors stay beside unmodified authoring text; core rules remain shared.
use super::journey::focus;
use super::*;
const IDS: &[&str] = &[
    "entrytype",
    "title",
    "description",
    "topics",
    "language",
    "contenttype",
    "source",
];
// Preserve unsupported imported text visibly, without making it a valid category.
pub(super) fn restore_category(value: &str) {
    if let Some(old) = doc().get_element_by_id("saved-category") {
        old.remove();
    }
    let select = el("entrytype")
        .dyn_into::<web_sys::HtmlSelectElement>()
        .unwrap();
    select.set_value(value);
    if select.value() != value || value.is_empty() {
        let option = doc().create_element("option").unwrap();
        option.set_id("saved-category");
        option.set_attribute("value", value).unwrap();
        option.set_attribute("disabled", "").unwrap();
        option.set_text_content(Some(&format!("Unrecognized saved category: {value}")));
        select.append_child(&option).unwrap();
        select.set_value(value);
    }
}
pub(super) fn apply_format(a: &Rc<RefCell<App>>) -> Result<String> {
    let format = value("mimechoice");
    if format.is_empty() {
        return Err("MIME_FORMAT_REQUIRED");
    }
    if format != "custom" {
        input("contenttype").set_value(&format);
    }
    content::description_changed(a);
    text("format-help", "");
    invalidate_review(a);
    journey::hidden("custom-format-field", format != "custom");
    field("contenttype", None);
    authoring::save_tab(a);
    refresh(a);
    let message = "Format saved. Review the updated description before payment; the uploaded content reference is kept.";
    Ok(message.into())
}
pub(super) fn topics() {
    let raw = area("topics").value();
    let count = raw
        .split([',', '\n'])
        .filter(|s| !s.trim().is_empty())
        .count();
    text("topic-count", &format!("{count} of 5 topics"));
}
// Publisher guidance only. None of these choices grants permission to submit.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Need {
    target: &'static str,
    action: &'static str,
}

impl Need {
    fn new(target: &'static str, action: &'static str) -> Self {
        Self { target, action }
    }
}

fn file_step(action: &str, target: &str) -> Need {
    let label = match action {
        "wait" => {
            return Need::new(
                "upload-prerequisite",
                "Wait for the storage check to finish",
            )
        }
        "invalid" => return Need::new("contentfile", "Choose a supported file up to 256 KiB"),
        "uploaded" => {
            return Need::new(
                "contentfile",
                "Reselect the file to check it against the active content",
            )
        }
        "unlock" => return Need::new("postage-password", "Unlock storage for this file"),
        "setup" => match target {
            "postage-password" => {
                return Need::new(
                    "postage-password",
                    "Create or restore storage for this file",
                )
            }
            "postage-backup" => return Need::new("postage-backup", "Save your storage backup"),
            "postage-saved" => return Need::new("postage-saved", "Confirm you saved the backup"),
            "postage-wallet" => {
                return Need::new("postage-wallet", "Connect the storage wallet on Sepolia")
            }
            "postage-quote" => return Need::new("postage-quote", "Review the storage cost"),
            "postage-pay" => {
                return Need::new(
                    "postage-pay",
                    "Review the quoted amount and authorize storage",
                )
            }
            _ => "Check storage setup for this file",
        },
        // The main check selects the matching request before reconciliation.
        "payment" => "Check the saved storage payment",
        "verify" => "Check the previous upload before sending again",
        "retry" => "Review the earlier attempt before retrying the upload",
        "retry-check" => "Retry the storage check",
        "upload" => "Upload the selected file to public Swarm",
        _ => return Need::new("contentfile", "Choose your local file"),
    };
    Need::new("uploadcontent", label)
}

fn bee_step(checking: bool) -> Need {
    Need::new(
        "uploadcontent",
        if checking {
            "Check the previous Bee upload without sending the file again"
        } else {
            "Upload the selected file to public Swarm using Bee"
        },
    )
}

fn field_step(id: &'static str, code: &str) -> Need {
    let label = match code {
        "TITLE" => "Enter a title of 1–200 characters",
        "DESCRIPTION_REQUIRED" => "Add a description",
        "DESCRIPTION" => "Shorten the description to 5,000 characters",
        "TOPIC_COUNT" => "Enter one to five topics",
        "TOPIC_LENGTH" => "Use 1–64 characters per topic",
        "DUPLICATE_TOPICS" => "Remove duplicate topics",
        "TYPE" => "Choose a supported category",
        "CONTENT_TYPE" => "Correct the file format",
        "LANGUAGE" => "Correct or remove the language code",
        "SOURCE" => "Shorten or remove the source",
        "METADATA_SIZE" => "Shorten the combined publication details",
        _ => "Check this field",
    };
    Need::new(id, label)
}

fn reference_step(empty: bool, valid: bool, external: bool) -> Need {
    if empty {
        Need::new("reference-entry", "Paste a Swarm content reference")
    } else if !valid {
        Need::new(
            "reference-entry",
            "Correct the reference · 64 hex digits, not all zero",
        )
    } else if external {
        Need::new(
            "use-reference",
            "Prepare separate inspection for this reference",
        )
    } else {
        Need::new("use-reference", "Verify and use the entered reference")
    }
}

fn viewer_step(has_url: bool, requested: bool) -> Need {
    if !has_url {
        Need::new("contentgateway", "Set a valid separate viewer address")
    } else if requested {
        Need::new(
            "accept-external",
            "Confirm only after inspecting the exact content",
        )
    } else {
        Need::new("contentviewer", "Open and inspect the content separately")
    }
}

fn content_step(a: &Rc<RefCell<App>>) -> Option<Need> {
    if content::ready(a) {
        return None;
    }
    let s = a.borrow();
    let assets = &s.assets;
    let link = s.journey.reference_route;
    let current = swarm_core::publisher::normalize_reference(&value("reference")).ok();
    let collection = input("contentcollection").checked();
    let viewer = || {
        viewer_step(
            el("contentviewer").has_attribute("href"),
            !el("accept-external").has_attribute("hidden"),
        )
    };
    if content::external_pending(a)
        && (!s.content.mismatch
            || swarm_core::publisher::normalize_reference(value("reference-entry").trim()).ok()
                != current)
    {
        return Some(viewer());
    }
    if link && (assets.editing_link || current.is_none() && assets.pending.is_none()) {
        let raw = value("reference-entry");
        return Some(reference_step(
            raw.trim().is_empty(),
            swarm_core::publisher::normalize_reference(raw.trim()).is_ok(),
            input("entry-collection").checked() || input("entry-external").checked(),
        ));
    }
    if assets.pending.is_some()
        || !link
            && assets.recovery != assets::LocalRecovery::None
            && !assets.editing_link
            && s.content.checked.is_none()
    {
        if link {
            return Some(Need::new(
                "choose-file",
                "Return to Local file to finish the selection, or clear it",
            ));
        }
        if input("contentfile")
            .files()
            .and_then(|files| files.get(0))
            .is_none()
        {
            return Some(Need::new(
                "contentfile",
                "Reselect the pending local file, or clear the selection",
            ));
        }
        if assets.recovery == assets::LocalRecovery::Check {
            return Some(Need::new(
                "use-saved-file",
                "Check the saved Swarm copy before uploading",
            ));
        }
        if s.upload
            .as_ref()
            .is_some_and(|config| config["browser"] == true)
        {
            let (action, _, target) = storage::upload_state();
            if matches!(action.as_str(), "upload" | "retry") && s.content.needs_inspection() {
                return Some(Need::new(
                    "localack",
                    "Inspect the selected file before uploading",
                ));
            }
            return Some(file_step(&action, &target));
        }
        return Some(if s.upload.is_none() {
            Need::new("own-bee-setup", "Apply the upload connection")
        } else if !s.content.bee_check && s.content.needs_inspection() {
            Need::new("localack", "Inspect the selected file before uploading")
        } else {
            bee_step(s.content.bee_check)
        });
    }
    if assets.editing_link {
        return Some(Need::new(
            "choose-reference",
            "Return to Swarm reference to finish the change, or clear it",
        ));
    }
    let Some(address) = current else {
        return Some(if !assets.file_reference.is_empty() {
            Need::new("use-saved-file", "Verify and use the saved Swarm file")
        } else {
            Need::new("contentfile", "Choose a local file")
        });
    };
    if s.content.mismatch {
        return Some(Need::new(
            if link {
                "reference-entry"
            } else {
                "contentfile"
            },
            "Bytes did not match · correct the content or verify again",
        ));
    }
    if collection && cfg!(feature = "isolated-publisher") {
        return Some(Need::new(
            if link {
                "reference-entry"
            } else {
                "contentfile"
            },
            "Choose a raw file here or inspect the collection in standalone Publisher",
        ));
    }
    if !content::external_confirmed(&s.content)
        && !s
            .content
            .checked
            .as_ref()
            .is_some_and(|(r, _)| *r == address && !collection)
    {
        return Some(if collection {
            viewer()
        } else {
            Need::new(
                "checkcontent",
                "Verify the active Swarm content for inspection",
            )
        });
    }
    // A missing description has its own field error. Do not point at a disabled checkbox.
    (!area("description").value().trim().is_empty()).then_some(Need::new(
        "contentack",
        "Inspect the active content and confirm the description matches",
    ))
}
pub(super) fn message(code: &str) -> &'static str {
    match code {
        "REFERENCE"=>"Enter the nonzero 64 hexadecimal digits of the content reference, optionally starting with 0x. Paste the reference, not a gateway URL, filename or encrypted 128-digit reference.",
        "TYPE"=>"Choose article, post, comment, image, video, audio, document, dataset or other.",
        "TITLE"=>"Enter a title of 1 to 200 Unicode characters.",
        "DESCRIPTION"=>"Shorten the description to 5000 Unicode characters or fewer.",
        "DESCRIPTION_REQUIRED"=>"Describe what readers will find in this publication.",
        "TOPIC_COUNT"=>"Enter one to five nonempty topics, separated by commas or line breaks. Blank lines are ignored.",
        "TOPIC_LENGTH"=>"Each topic must have 1 to 64 Unicode characters after case and spacing normalization.",
        "DUPLICATE_TOPICS"=>"Remove duplicate topics. Case, Unicode normalization and extra spacing can make two topics identical.",
        "LANGUAGE"=>"Leave language empty, or use a code such as en or en-US. Use a 2–3-letter first part and 2–8-letter/digit later parts, within 35 characters.",
        "CONTENT_TYPE"=>"Enter a lowercase media type such as text/plain or image/png, up to 255 characters. Parameters need a nonempty name=value without spaces inside it.",
        "SOURCE"=>"Shorten source to 2048 Unicode characters or fewer. This optional value is your declaration, not independently verified evidence.",
        "METADATA_SIZE"=>"The combined metadata is too large. Shorten its fields to fit the 256 KiB metadata limit.",
        _=>"Check this field before continuing.",
    }
}

pub(super) fn refresh(a: &Rc<RefCell<App>>) {
    let s = a.borrow();
    let show = s.journey.view == journey::View::Review && s.draft.is_none();
    let editor = s.journey.view == journey::View::Editor;
    drop(s);
    if editor || show {
        check(a, false);
    }
}

pub(super) fn inspect(a: &Rc<RefCell<App>>) {
    let Some(need) = content_step(a) else { return };
    if el(need.target)
        .closest("#content-inspection")
        .ok()
        .flatten()
        .is_none()
    {
        journey::show(a, journey::View::Editor, true);
    }
    focus(need.target);
}
pub(super) fn field(id: &str, error: Option<&str>) {
    text(&format!("{id}-error"), error.unwrap_or(""));
    if error.is_some() {
        el(id).set_attribute("aria-invalid", "true").unwrap();
    } else {
        el(id).remove_attribute("aria-invalid").unwrap();
    }
}
pub(super) fn focus_first() {
    if let Ok(Some(first)) = el("field-summary").query_selector("[data-requirement]") {
        if let Some(id) = first.get_attribute("data-requirement") {
            focus(&id);
        }
    }
}

fn summary(needs: &[Need]) {
    let panel = el("field-summary");
    // Keep keyboard focus on unchanged actions during storage and receipt refreshes.
    let key = needs
        .iter()
        .map(|n| format!("{}:{}", n.target, n.action))
        .collect::<Vec<_>>()
        .join("|");
    if panel.get_attribute("data-state").as_deref() == Some(&key) {
        return;
    }
    panel.set_attribute("data-state", &key).unwrap();
    panel.set_text_content(None);
    if needs.is_empty() {
        return;
    }
    let heading = doc().create_element("strong").unwrap();
    heading.set_text_content(Some("Before review"));
    panel.append_child(&heading).unwrap();
    for need in needs {
        let button = doc().create_element("button").unwrap();
        button.set_class_name("utility");
        button.set_attribute("type", "button").unwrap();
        button
            .set_attribute("data-requirement", need.target)
            .unwrap();
        button.set_text_content(Some(&format!("Go to · {}", need.action)));
        panel.append_child(&button).unwrap();
    }
}

pub(super) fn check(a: &Rc<RefCell<App>>, first: bool) -> bool {
    if first {
        a.borrow_mut().validation_shown = true;
    }
    let shown = a.borrow().validation_shown;
    let content = content_step(a);
    let mut needs = Vec::new();
    if let Some(step) = content.filter(|n| n.target != "contentack") {
        needs.push(step);
    }
    let mut fields = authoring_fields();
    for topic in &mut fields.topics {
        *topic = js_sys::JsString::from(topic.as_str())
            .normalize("NFC")
            .to_lower_case()
            .normalize("NFC")
            .as_string()
            .unwrap_or_default();
    }
    let issues = fields.field_issues();
    for &id in IDS {
        let mut messages = Vec::new();
        for issue in issues.iter().filter(|e| e.field == id) {
            messages.push(message(issue.code));
            needs.push(field_step(id, issue.code));
        }
        if shown {
            field(
                id,
                (!messages.is_empty()).then_some(messages.join(" ").as_str()),
            );
        }
    }
    if let Some(ack) = content.filter(|n| n.target == "contentack") {
        needs.push(ack);
    }
    if a.borrow().journey.view == journey::View::Editor {
        let next = needs
            .first()
            .copied()
            .unwrap_or(Need::new("draft", "Review publication"));
        let step = if content.is_some_and(|n| n.target == next.target) {
            "content"
        } else if !issues.is_empty() {
            "description"
        } else {
            "review"
        };
        let _ = el("editor").set_attribute("data-step", step);
        let _ = el("editor").set_attribute("data-next", next.target);
        text(
            "content-stage",
            if content::ready(a) {
                "Inspected"
            } else if step == "content" {
                "Current"
            } else {
                "Inspection pending"
            },
        );
        text(
            "description-stage",
            if issues.is_empty() {
                "Ready"
            } else if step == "description" {
                "Current"
            } else {
                ""
            },
        );
        let cue = el("editor-next");
        let followup = a.borrow().journey.readiness;
        if next.target == "draft" || followup.approval_open || followup.submission_open {
            let _ = cue.remove_attribute("data-requirement");
            let _ = cue.set_attribute("data-view-link", "review");
            text(
                "editor-next",
                if followup.approval_open || followup.submission_open {
                    "Check saved payment in Review"
                } else if followup.complete {
                    "View submission in Review"
                } else if followup.recorded {
                    "Verify submission in Review"
                } else {
                    "Continue to review"
                },
            );
        } else {
            let _ = cue.remove_attribute("data-view-link");
            let _ = cue.set_attribute("data-requirement", next.target);
            text("editor-next", &format!("Next · {}", next.action));
        }
        journey::hidden("editor-next", false);
        for id in [
            "use-reference",
            "uploadcontent",
            "use-saved-file",
            "accept-external",
            "checkcontent",
            "draft",
        ] {
            let primary =
                next.target == id || (id == "uploadcontent" && next.target.starts_with("postage-"));
            let _ = el(id).set_attribute("data-primary", if primary { "true" } else { "false" });
        }
    }
    if a.borrow().journey.view == journey::View::Review {
        let label = needs.first().map_or("Review publication".into(), |step| {
            format!("Go to editor · {}", step.action)
        });
        text("review-start", &label);
        journey::hidden("review-start", a.borrow().busy);
    }
    if shown {
        field(
            "contentfile",
            content
                .filter(|n| n.target == "contentfile")
                .map(|n| n.action),
        );
        if let Some(step) = content.filter(|n| n.target == "reference-entry") {
            text("reference-error", step.action);
            let _ = el("reference-entry").set_attribute("aria-invalid", "true");
        } else {
            text("reference-error", "");
            let _ = el("reference-entry").remove_attribute("aria-invalid");
        }
        summary(&needs);
        if first {
            focus_first();
        }
    }
    needs.is_empty() && content::ready(a)
}
pub(super) fn fee(a: &Rc<RefCell<App>>) {
    let s = a.borrow();
    let Some(p) = &s.profile else {
        field("fee", None);
        return;
    };
    if value("fee").is_empty() {
        field("fee", None);
        return;
    }
    let error=match crate::browser::token_amounts::parse(&value("fee"),p.display.as_ref()) {
        Err("FEE_OVERFLOW")=>Some("The fee exceeds the contract's 128-bit amount limit. Enter a smaller value; no rounding or truncation is applied.".to_string()),
        Err(_)=>Some(p.display.as_ref().map(|d|format!("Enter a nonnegative decimal with at most {} fractional digits. Do not use commas or exponents.",d.decimals)).unwrap_or_else(||"Enter a nonnegative integer number of base units. This profile supplies no decimal display settings.".into())),
        Ok(n) if s.funding.as_ref().is_some_and(|f|n<f.minimum)=>Some("The fee is below the current minimum. Choose the minimum or enter a higher fee.".into()),
        _=>None,
    };
    field("fee", error.as_deref());
}
pub(super) fn action_error(action: Action, code: &str) {
    let (id,help)=match code {
        "INVALID_BATCH"=>("beebatch","Enter a nonzero 64-digit postage batch ID from your Bee node. Do not enter a URL or a transaction hash."),
        "INVALID_UPLOAD_AUTHORIZATION"=>("beeauth","Use a single-line authorization value or leave it empty. This local access setting is never saved into authoring files."),
        "INVALID_GATEWAY_URL"|"INVALID_ACCESS_URL" if action==Action::ApplyBee=>("beeendpoint","Enter your Bee API base URL: HTTPS, or loopback HTTP. Do not include credentials, a query, or a /bytes/reference suffix."),
        "SEPARATE_CONTENT_ORIGIN_REQUIRED"=>("contentgateway","Choose a gateway with a different scheme/host/port origin from this publisher."),
        "INVALID_ACCESS_URL"|"INVALID_GATEWAY_URL"|"CONTENT_ENDPOINT_REQUIRED" if action==Action::CheckContent =>("contentgateway","Enter a content gateway base URL using HTTPS, or loopback HTTP. Do not include credentials, a query or a fragment. Opening content also requires a different origin from this publisher."),
        "MIME_FORMAT_REQUIRED"=>("contenttype","Choose a common file format above, then apply it. You can also enter its MIME type here."),
        "FILE_SIZE_LIMIT"|"CONTENT_FILE_REQUIRED" if cfg!(feature="isolated-publisher")=>("contentfile","Select a raw file up to 256 KiB. For collections or larger files use standalone Publisher."),
        "FILE_SIZE_LIMIT"|"CONTENT_FILE_REQUIRED"=>("contentfile","Choose an unencrypted raw file no larger than 256 KiB for this uploader. Larger files and collections use the linked external upload workflow."),
        "INVALID_REFERENCE"=>{
            text("reference-error",message("REFERENCE"));
            let _=el("reference-entry").set_attribute("aria-invalid","true");
            let _=input("reference-entry").focus();
            return;
        }

        _=>return,
    };
    field(id, Some(help));
    journey::open_ancestors(&el(id));
    let _ = el(id).dyn_into::<web_sys::HtmlElement>().unwrap().focus();
}
