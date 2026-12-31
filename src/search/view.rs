//! Reader presentation. Result controls stay mounted during per-item checks.
use super::*;
pub(super) fn text(app: &Shared, id: &str, value: &str) {
    element(app, id).set_text_content(Some(value));
}
pub(super) fn hidden(app: &Shared, id: &str, hide: bool) {
    let e = element(app, id);
    if hide {
        let _ = e.set_attribute("hidden", "");
    } else {
        let _ = e.remove_attribute("hidden");
    }
}
pub(super) fn focus(app: &Shared, id: &str) {
    let _ = element(app, id)
        .unchecked_into::<web_sys::HtmlElement>()
        .focus();
}
fn disabled(app: &Shared, id: &str, value: bool) {
    let e = element(app, id);
    if value {
        let _ = e.set_attribute("disabled", "");
    } else {
        let _ = e.remove_attribute("disabled");
    }
}
pub(super) fn message(code: &str) -> String {
    let meaning=match code {
        "UNKNOWN_CASE_VERSION"=>"This official case version is unavailable in this build. Keep the reference and use an updated application.",
        "ENTRY_VERSION_MISMATCH"|"CASE_VERSION_MISMATCH"|"DEPLOYMENT_VERSION_MISMATCH"=>"The case version or its original guidelines could not be authenticated. Retry the read; no content link was enabled.",
        "INVALID_TOPIC"=>"Enter a complete topic of 1–64 characters.",
        "TOO_MANY_TOPICS"=>"Enter up to five different topics, one per line.",
        "LOAD_SEARCH_PROFILE"=>"Official configuration unavailable. Reload the application.",
        "ENTRY_NO_LONGER_LISTED"=>"This item no longer matches the current listing. No content link is available. Run a fresh search for updated results.",
        "SWARM_REFERENCE_MISMATCH"=>"The retrieved description does not match its published reference. Content cannot be opened safely. Retry later.",
        "SOURCE_BLOCK_CHANGED"=>"The search source block was replaced. These results are retained for context; search again.",
        "SOURCE_CHAIN_CHANGED"=>"The service returned data from the wrong network. Content remains unavailable. Retry later.",
        "SWARM_PEERS_UNAVAILABLE"=>"No Swarm peer is available yet. Retry when the connection is available; no wallet or payment is needed.",
        "SWARM_READ_BUSY"=>"Earlier reads are still finishing. Wait a moment, then retry. No wallet or payment is needed.",
        "SWARM_READ_FAILED"=>"Swarm could not retrieve this item. Retry the read; completed results remain available.",
        "SWARM_READ_TIMEOUT"=>"Swarm did not return a chunk within two minutes. This read has stopped; retry when ready. Other reads are not cancelled.",
        "RESOURCE_UNAVAILABLE"|"RESOURCE_READ_FAILED"|"RPC_READ_FAILED"=>"The service could not be reached. Your results are retained; retry when the connection is available.",
        "INCOMPLETE_SEARCH_RESULT"=>"Run the search again before opening content.",
        "UNUSABLE_REFERENCES"=>"The recorded content or metadata reference cannot be used. No content action is available.",
        _=>"This read could not be verified. The affected evidence was not accepted. Retry or search again.",
    };
    meaning.to_owned()
}
pub(super) fn source_changed(code: &str) -> bool {
    matches!(
        code,
        "SOURCE_BLOCK_CHANGED"
            | "SOURCE_CHAIN_CHANGED"
            | "DEPLOYMENT_MISMATCH_RUNTIME"
            | "DEPLOYMENT_MISMATCH_LINK"
            | "DEPLOYMENT_MISMATCH_GUIDELINES"
    )
}
pub(super) fn show_failure(app: &Shared, task: Task, code: &'static str) {
    let source_changed = source_changed(code);
    if source_changed {
        app.borrow_mut().stop_discovery(Ahead::Incomplete);
        app.borrow().stop_descriptions();
        if let Some(s) = &mut app.borrow_mut().session {
            s.blocked = true;
            for r in &mut s.rows {
                r.link = None;
                r.checked = None;
            }
        }
    }
    match task {
        Task::Row(i) if !source_changed => {
            if let Some(row) = app
                .borrow_mut()
                .session
                .as_mut()
                .and_then(|s| s.rows.get_mut(i))
            {
                row.error = Some(code);
                row.link = None;
                if code != "ENTRY_NO_LONGER_LISTED" {
                    row.checked = None;
                }
            }
            update_row(app, i);
        }
        _ => text(app, "search-error", &message(code)),
    }
}
pub(super) fn refresh(app: &Shared) {
    refresh_summary(app);
    for i in 0..app.borrow().row_callbacks.len() {
        update_row(app, i);
    }
}
pub(super) fn refresh_summary(app: &Shared) {
    let a = app.borrow();
    let busy = a.busy.is_some();
    let profile = a.profile.is_some();
    hidden(app, "result-section", a.last_query.is_none());
    let _ =
        element(app, "search-main").set_attribute("aria-busy", if busy { "true" } else { "false" });
    text(
        app,
        "search-prerequisite",
        if profile {
            ""
        } else {
            "Official configuration unavailable. Reload the application."
        },
    );
    hidden(app, "search-prerequisite", profile);
    disabled(app, "search", busy || !profile);
    hidden(app, "cancel", !busy && !matches!(a.ahead, Ahead::Reading));
    disabled(app, "previous", busy);
    disabled(app, "next", busy);
    disabled(app, "retry", busy);
    disabled(app, "fresh", busy);
    hidden(app, "fresh", busy || a.last_query.is_none());
    text(
        app,
        "fresh",
        if matches!(a.ahead, Ahead::Interrupted(_)) {
            "Retry connection"
        } else {
            "Refresh results"
        },
    );
    if let Some(s) = &a.session {
        text(app, "applied-query", &s.query.label);
        text(
            app,
            "ranking-progress",
            &if s.blocked {
                String::new()
            } else if matches!(a.ahead, Ahead::Interrupted(_)) {
                "Connection interrupted. Results are incomplete. Retry to continue from the last verified position.".into()
            } else if matches!(a.ahead, Ahead::Incomplete) {
                "Search incomplete. Refresh results to check again.".into()
            } else if matches!(a.ahead, Ahead::Reading) {
                "Checking for more matches…".into()
            } else if matches!(a.ahead, Ahead::Ready(_)) {
                "More matches are available.".into()
            } else if s.done() {
                if s.cursor.related {
                    "Finished checking the available related topics.".into()
                } else if !s.vocabulary_available {
                    "Related topics unavailable. Exact matches only.".into()
                } else {
                    "Exact topics checked.".into()
                }
            } else if s.exact_remaining() {
                let unit = if s.cursor.matches == 1 {
                    "topic"
                } else {
                    "topics"
                };
                format!(
                    "Exact matches · {} of {} entries checked for matches to {} {unit}.",
                    s.cursor.offset,
                    s.count(),
                    s.cursor.matches
                )
            } else {
                "Checking related topics…".into()
            },
        );
        text(
            app,
            "range",
            &format!("Page {} · {} matches", s.page + 1, s.rows.len()),
        );
        let summary = if busy {
            if matches!(a.busy, Some(Task::Row(_))) {
                "Checking the selected listing…"
            } else {
                "Finding and verifying content…"
            }
        } else if s.blocked {
            "These results could not be verified. Search again before opening content."
        } else if s.rows.is_empty() && !s.done() {
            ""
        } else if s.rows.is_empty() {
            "No listings found for the topics checked. Try another topic."
        } else {
            "Select a result to check its current listing and open content."
        };
        text(app, "notice", summary);
        hidden(app, "previous", s.previous.is_empty() || s.blocked);
        let more = matches!(&a.ahead, Ahead::Ready(n) if !n.rows.is_empty());
        hidden(
            app,
            "next",
            s.blocked || s.rows.len() < s.profile.page_size || !more,
        );
        hidden(
            app,
            "retry",
            s.blocked
                || !s
                    .rows
                    .iter()
                    .any(|r| matches!(r.description, Description::Unavailable)),
        );
        let changed = query(app)
            .map(|q| q.signature != s.query.signature)
            .unwrap_or(true);
        text(
            app,
            "pending-query",
            if changed {
                "Search to apply your changes."
            } else {
                ""
            },
        );
    } else {
        text(app, "range", "");
        text(app, "ranking-progress", "");
        text(app, "pending-query", "");
        for id in ["previous", "next", "retry"] {
            hidden(app, id, true);
        }
        text(
            app,
            "notice",
            if busy {
                "Finding and verifying content…"
            } else {
                "Enter a topic to find content."
            },
        );
    }
}
fn time(ms: f64) -> String {
    js_sys::Date::new(&JsValue::from_f64(ms))
        .to_iso_string()
        .as_string()
        .unwrap_or_default()
        .replace('T', " ")
        .trim_end_matches('Z')
        .to_owned()
        + " UTC"
}
pub(super) fn render_rows(app: &Shared) {
    let root = element(app, "results");
    root.set_text_content(None);
    app.borrow_mut().row_callbacks.clear();
    append_rows(app);
}
pub(super) fn append_rows(app: &Shared) {
    let root = element(app, "results");
    let lo = app.borrow().row_callbacks.len();
    let hi = app.borrow().session.as_ref().map_or(0, |s| s.rows.len());
    for i in lo..hi {
        let article = app.borrow().document.create_element("details").unwrap();
        article.set_id(&format!("result-{i}"));
        article.set_class_name("listing-card");
        article
            .set_attribute("aria-labelledby", &format!("title-{i}"))
            .unwrap();
        // Only this static template is HTML. Every fetched value is inserted as text.
        article.set_inner_html(&format!(r#"<summary id="select-{i}"><h3 id="title-{i}"></h3><span id="matched-{i}" class="matched-topics hint"></span></summary><p id="description-{i}" class="description"></p><p id="attributes-{i}" class="attributes"></p><p id="publisher-source-{i}" class="hint"></p><div id="row-actions-{i}" class="row-actions"><button id="check-{i}" class="secondary">Check current listing</button><a id="open-{i}" class="open-content" target="_blank" rel="noopener noreferrer" hidden>Open content separately</a></div><p id="row-status-{i}" class="row-status" role="status" aria-live="polite"></p><a id="collection-{i}" target="_blank" rel="noopener noreferrer" hidden>Open as a file collection</a>
<details id="approvals-{i}"><summary>Approvals at search time</summary>
<p class="hint">The current listing check covers the first topic. Copy one reference into Request removal in Publisher to review all topics for that approval.</p></details>"#));
        root.append_child(&article).unwrap();
        let details = element(app, &format!("approvals-{i}"));
        let state = app.borrow();
        for (name, reference) in &state.session.as_ref().unwrap().rows[i].approvals {
            let label = state.document.create_element("label").unwrap();
            label.set_text_content(Some(name));
            let field = state.document.create_element("input").unwrap();
            field.set_attribute("readonly", "").unwrap();
            field.set_attribute("value", reference).unwrap();
            label.append_child(&field).unwrap();
            details.append_child(&label).unwrap();
        }
        drop(state);
        let a = app.clone();
        let cb = Closure::<dyn FnMut(web_sys::Event)>::new(move |event: web_sys::Event| {
            let busy = a.borrow().busy;
            if busy.is_some() && !matches!(busy, Some(Task::Row(_))) {
                event.prevent_default();
                return;
            }
            let is_summary = event
                .current_target()
                .and_then(|n| n.dyn_into::<web_sys::Element>().ok())
                .is_some_and(|n| n.tag_name() == "SUMMARY");
            let card = element(&a, &format!("result-{i}"));
            if is_summary {
                event.prevent_default();
                if card.has_attribute("open") {
                    clear_listing_check(&a);
                    let _ = card.remove_attribute("open");
                    refresh(&a);
                    discover(&a);
                    return;
                }
                let _ = card.set_attribute("open", "");
            }
            if !card.has_attribute("open") {
                return;
            }
            if a.borrow()
                .session
                .as_ref()
                .is_some_and(|s| !s.blocked && s.rows.get(i).is_some())
            {
                start_work(a.clone(), Task::Row(i), move |a| open(a, i));
            } else {
                clear_listing_check(&a);
                refresh(&a);
            }
        });
        element(app, &format!("select-{i}"))
            .add_event_listener_with_callback("click", cb.as_ref().unchecked_ref())
            .unwrap();
        element(app, &format!("check-{i}"))
            .add_event_listener_with_callback("click", cb.as_ref().unchecked_ref())
            .unwrap();
        app.borrow_mut().row_callbacks.push(cb);
        update_row(app, i);
    }
    refresh_summary(app);
}
pub(super) fn update_row(app: &Shared, i: usize) {
    let a = app.borrow();
    let Some(s) = &a.session else {
        return;
    };
    let Some(r) = s.rows.get(i) else {
        return;
    };
    if a.document
        .get_element_by_id(&format!("title-{i}"))
        .is_none()
    {
        return;
    }
    let position = format!("{} on page {}", i + 1, s.page + 1);
    let fallback;
    let title = match &r.description {
        Description::Ready(m) => m.title.as_str(),
        _ => {
            fallback = format!("Publication · Case {}", r.binding.case_id.to_decimal());
            &fallback
        }
    };
    text(app, &format!("title-{i}"), title);
    text(
        app,
        &format!("matched-{i}"),
        &if r.related {
            format!("Related at search time: {}", r.matched.join(" · "))
        } else {
            format!("Matched at search time: {}", r.matched.join(", "))
        },
    );
    if let Description::Ready(m) = &r.description {
        text(
            app,
            &format!("description-{i}"),
            m.description
                .as_deref()
                .unwrap_or("No description supplied."),
        );
        text(
            app,
            &format!("attributes-{i}"),
            &format!(
                "{} · {} · {} · {}",
                m.entry_type,
                m.language.as_deref().unwrap_or("Language not supplied"),
                m.content_type,
                m.topics.join(", ")
            ),
        );
        text(
            app,
            &format!("publisher-source-{i}"),
            &m.source
                .as_ref()
                .map(|v| format!("Publisher-supplied source: {v}"))
                .unwrap_or_default(),
        );
    } else {
        for key in ["description", "attributes", "publisher-source"] {
            text(app, &format!("{key}-{i}"), "");
        }
    }
    let action = element(app, &format!("check-{i}"));
    action
        .set_attribute(
            "aria-label",
            &format!("Check current listing for {title}, result {position}"),
        )
        .unwrap();
    let actionable = !s.blocked;
    hidden(app, &format!("approvals-{i}"), s.blocked);
    hidden(app, &format!("check-{i}"), !actionable);
    // aria-disabled preserves the focused button while its asynchronous read runs.
    action
        .set_attribute(
            "aria-disabled",
            if a.busy.is_some() { "true" } else { "false" },
        )
        .unwrap();
    let _ = element(app, &format!("select-{i}")).set_attribute(
        "aria-disabled",
        if a.busy.is_some() && !matches!(a.busy, Some(Task::Row(_))) {
            "true"
        } else {
            "false"
        },
    );
    let busy = a.busy == Some(Task::Row(i));
    let _ = element(app, &format!("result-{i}"))
        .set_attribute("aria-busy", if busy { "true" } else { "false" });
    action.set_class_name("secondary utility");
    action.set_text_content(Some(if r.error.is_some() {
        "Retry listing check"
    } else {
        "Refresh listing status"
    }));
    let status = if busy {
        "Checking current listing…".into()
    } else if s.blocked {
        "Couldn't check listing. Search again to retry.".into()
    } else if let Some(e) = r.error {
        if e == "ENTRY_NO_LONGER_LISTED" {
            r.checked
                .as_ref()
                .map(|(_, at)| format!("No longer listed. Checked {}.", time(*at)))
                .unwrap_or_else(|| "No longer listed".into())
        } else if e == "ENTRY_CONTEXT_CHANGED" {
            "The listing changed since this search. Run a fresh search.".into()
        } else {
            "Couldn't verify this listing. Retry the check; content remains unavailable.".into()
        }
    } else if let Some((_, at)) = &r.checked {
        format!("Still listed · Checked {}.", time(*at))
    } else if matches!(r.description, Description::Ready(_)) {
        "Select this result to check its current listing.".into()
    } else if matches!(r.description, Description::Unavailable) {
        "Description unavailable. Retry to verify this item.".into()
    } else {
        "Listing found. Checking its description…".into()
    };
    text(app, &format!("row-status-{i}"), &status);
    element(app, &format!("row-status-{i}")).set_class_name(if busy {
        "row-status callout info"
    } else if r.error == Some("ENTRY_NO_LONGER_LISTED") {
        "row-status callout warning"
    } else if r.error.is_some() || s.blocked {
        "row-status callout error"
    } else if r.checked.is_some() {
        "row-status callout success"
    } else {
        "row-status"
    });
    let link = element(app, &format!("open-{i}"));
    link.set_text_content(Some("Open content"));
    hidden(app, &format!("open-{i}"), r.link.is_none() || !actionable);
    if let Some(url) = &r.link {
        link.set_attribute("href", url).unwrap();
        link.set_attribute(
            "aria-label",
            &format!("Open {title} separately, result {position}"),
        )
        .unwrap();
    } else {
        let _ = link.remove_attribute("href");
    }
    let collection = element(app, &format!("collection-{i}"));
    let collection_url = if r.link.is_some() && actionable {
        content_origin().ok().and_then(|origin| {
            separate_content_url(
                &s.profile.content_gateway,
                "bzz",
                &r.binding.content,
                &origin,
            )
            .ok()
        })
    } else {
        None
    };
    hidden(app, &format!("collection-{i}"), collection_url.is_none());
    if let Some(url) = collection_url {
        let _ = collection.set_attribute("href", &url);
    } else {
        let _ = collection.remove_attribute("href");
    }
}
