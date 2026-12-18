//! Read-only reader journey. No wallet, transaction or private storage API.
mod reader;
mod setup;
mod view;
use crate::browser::BrowserResult as Result;
use reader::{Context, Reader};
use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    rc::Rc,
};
use swarm_core::{
    moderator::{decode_bool, decode_case, decode_topics, SourceBlock, Uint256},
    review::{parse_metadata, separate_content_url, Metadata},
    search::*,
};
use view::*;
use wasm_bindgen::{closure::Closure, prelude::*, JsCast};
use wasm_bindgen_futures::spawn_local;
use web_sys::Document;
#[derive(Clone)]
struct Row {
    entry: String,
    topic: String,
    binding: Binding,
    matched: Vec<String>,
    metadata: Option<Metadata>,
    error: Option<&'static str>,
    link: Option<String>,
    checked: Option<(SourceBlock, f64)>,
}
#[derive(Clone)]
struct Query {
    topics: Vec<String>,
    names: Vec<String>,
    label: String,
    signature: String,
}
#[derive(Clone, Copy)]
struct RankCursor {
    matches: usize,
    offset: u64,
}
#[derive(Clone)]
struct Session {
    profile: SearchProfile,
    reader: Reader,
    ctx: Context,
    query: Query,
    blocked: bool,
    cursor: RankCursor,
    page_start: RankCursor,
    previous: VecDeque<(usize, RankCursor)>,
    rows: Vec<Row>,
    page: usize,
    done: bool,
    count: u64,
    counts: Vec<u64>,
}
#[derive(Clone, Copy, PartialEq)]
enum Task {
    Search,
    Page,
    Metadata,
    Row(usize),
}
struct App {
    document: Document,
    generation: Rc<Cell<u64>>,
    focus_revision: Rc<Cell<u64>>,
    profile: Option<SearchProfile>,
    session: Option<Session>,
    last_query: Option<Query>,
    busy: Option<Task>,
    row_callbacks: Vec<Closure<dyn FnMut(web_sys::Event)>>,
}
type Shared = Rc<RefCell<App>>;
fn element(app: &Shared, id: &str) -> web_sys::Element {
    app.borrow()
        .document
        .get_element_by_id(id)
        .expect("static search element")
}
fn invalidate(app: &Shared) {
    let mut a = app.borrow_mut();
    a.generation.set(a.generation.get().wrapping_add(1));
    a.session = None;
    a.busy = None;
    drop(a);
    element(app, "results").set_text_content(None);
    text(app, "search-error", "");
    refresh(app);
}
fn cancel(app: &Shared) {
    let mut a = app.borrow_mut();
    let task = a.busy;
    let next = a.generation.get().wrapping_add(1);
    a.generation.set(next);
    a.busy = None;
    if let Some(s) = &mut a.session {
        s.reader.expected = next;
    }
    drop(a);
    if matches!(task, Some(Task::Search | Task::Page)) {
        render_rows(app);
    }
    refresh(app);
    text(
        app,
        "search-error",
        "Read cancelled. Verified progress is kept; resume when ready.",
    );
    focus(app, "results-heading");
}
fn event<F>(app: &Shared, id: &str, name: &str, run: F) -> std::result::Result<(), JsValue>
where
    F: Fn(Shared) + 'static,
{
    let a = app.clone();
    let c = Closure::<dyn FnMut()>::new(move || run(a.clone()));
    element(app, id).add_event_listener_with_callback(name, c.as_ref().unchecked_ref())?;
    c.forget();
    Ok(())
}
fn button<F>(app: &Shared, id: &str, run: F) -> std::result::Result<(), JsValue>
where
    F: Fn(Shared) + 'static,
{
    event(app, id, "click", run)
}
// User activity revokes an asynchronous action's permission to move focus.
// Capture listeners run before Enter launches a query from the topic field.
fn bind_focus_intent(app: &Shared) -> std::result::Result<(), JsValue> {
    for name in [
        "focusin",
        "input",
        "change",
        "pointerdown",
        "keydown",
        "visibilitychange",
    ] {
        let revision = app.borrow().focus_revision.clone();
        let changed = Closure::<dyn FnMut()>::new(move || {
            revision.set(revision.get().wrapping_add(1));
        });
        app.borrow()
            .document
            .add_event_listener_with_callback_and_bool(
                name,
                changed.as_ref().unchecked_ref(),
                true,
            )?;
        changed.forget();
    }
    let revision = app.borrow().focus_revision.clone();
    let blurred = Closure::<dyn FnMut()>::new(move || {
        revision.set(revision.get().wrapping_add(1));
    });
    web_sys::window()
        .unwrap()
        .add_event_listener_with_callback("blur", blurred.as_ref().unchecked_ref())?;
    blurred.forget();
    Ok(())
}
// Revoke the old row read before clearing its visible evidence. Its cloned
// Reader keeps the old expected generation and cannot publish a late result.
fn clear_listing_check(app: &Shared) {
    let count = {
        let mut a = app.borrow_mut();
        let next = a.generation.get().wrapping_add(1);
        a.generation.set(next);
        a.busy = None;
        if let Some(s) = a.session.as_mut() {
            s.reader.expected = next;
            for row in &mut s.rows {
                row.link = None;
                row.checked = None;
                row.error = None;
            }
            s.rows.len()
        } else {
            0
        }
    };
    for row in 0..count {
        update_row(app, row);
    }
}
fn start_work<F, Fut>(app: Shared, task: Task, work: F)
where
    F: FnOnce(Shared) -> Fut + 'static,
    Fut: std::future::Future<Output = Result<()>> + 'static,
{
    let busy = app.borrow().busy;
    if busy.is_some() && !matches!(busy, Some(Task::Row(_))) {
        return;
    }
    if matches!(busy, Some(Task::Row(_))) || matches!(task, Task::Row(_)) {
        clear_listing_check(&app);
    }
    let focus_revision = app.borrow().focus_revision.get();
    app.borrow_mut().busy = Some(task);
    let generation = app.borrow().generation.get();
    text(&app, "search-error", "");
    refresh(&app);
    spawn_local(async move {
        if generation != app.borrow().generation.get() {
            return;
        }
        let result = work(app.clone()).await;
        let succeeded = result.is_ok();
        if generation != app.borrow().generation.get() {
            return;
        }
        app.borrow_mut().busy = None;
        if let Err(code) = result {
            show_failure(&app, task, code);
            if matches!(task, Task::Search | Task::Page) {
                render_rows(&app);
            }
        }
        refresh(&app);
        let still_owns_focus = app.borrow().focus_revision.get() == focus_revision;
        if still_owns_focus
            && ((succeeded && matches!(task, Task::Search | Task::Page))
                || matches!(task, Task::Metadata)
                || app.borrow().session.as_ref().is_some_and(|s| s.blocked))
        {
            focus(&app, "results-heading");
        }
    });
}
fn query(app: &Shared) -> Result<Query> {
    let raw = element(app, "topic")
        .unchecked_into::<web_sys::HtmlTextAreaElement>()
        .value();
    if raw.encode_utf16().count() > 4096 {
        return Err("INVALID_TOPIC");
    }
    let mut names = Vec::new();
    let mut topics = Vec::new();
    for line in raw.lines().filter(|line| !line.trim().is_empty()) {
        let (name, key) = normalize_topic(line).map_err(|e| e.0)?;
        if !topics.contains(&key) {
            names.push(name);
            topics.push(key);
        }
        if topics.len() > 5 {
            return Err("TOO_MANY_TOPICS");
        }
    }
    if topics.is_empty() {
        return Err("INVALID_TOPIC");
    }
    Ok(Query {
        topics,
        label: format!("Topics: {}", names.join(", ")),
        signature: names.join("\n"),
        names,
    })
}
fn launch_query(app: Shared) {
    if app.borrow().busy.is_some() {
        return;
    }
    if app.borrow().profile.is_none() {
        text(
            &app,
            "topic-feedback",
            "The official configuration is unavailable. Reload the application.",
        );
        return;
    }
    let q = match query(&app) {
        Ok(q) => q,
        Err(e) => {
            let _ = element(&app, "topic").set_attribute("aria-invalid", "true");
            text(&app, "topic-feedback", &message(e));
            return;
        }
    };
    element(&app, "topic")
        .unchecked_into::<web_sys::HtmlTextAreaElement>()
        .set_value(&q.signature);
    text(&app, "topic-feedback", "");
    launch_spec(app, q);
}
fn launch_spec(app: Shared, q: Query) {
    invalidate(&app);
    app.borrow_mut().last_query = Some(q.clone());
    text(&app, "applied-query", &q.label);
    start_work(app, Task::Search, move |a| begin(a, q));
}
async fn begin(app: Shared, query: Query) -> Result<()> {
    let p = app.borrow().profile.clone().ok_or("LOAD_SEARCH_PROFILE")?;
    let generation = app.borrow().generation.clone();
    let expected = generation.get();
    let reader = Reader {
        profile: p.access.clone(),
        generation,
        expected,
    };
    let ctx = reader.begin(None).await?;
    let mut counts = Vec::new();
    for topic in &query.topics {
        counts.push(
            Uint256::hex(
                &reader
                    .call(
                        &ctx,
                        &p.access.deployment.index.address,
                        "listedCount(bytes32)",
                        &topic[2..],
                    )
                    .await?,
            )
            .and_then(|n| n.as_u64())
            .map_err(|e| e.0)?,
        );
    }
    let count = counts.iter().try_fold(0u64, |total, count| {
        total.checked_add(*count).ok_or("INVALID_SEARCH_LIMIT")
    })?;
    let cursor = RankCursor {
        matches: counts.iter().filter(|n| **n > 0).count(),
        offset: 0,
    };
    let s = Session {
        profile: p,
        reader,
        ctx: ctx.clone(),
        query,
        blocked: false,
        cursor,
        page_start: cursor,
        previous: VecDeque::new(),
        rows: Vec::new(),
        page: 0,
        done: false,
        count,
        counts,
    };
    fill_page(app, s, ctx).await
}

// A user starts a search or requests a page, not each internal scan batch.
// Publish only verified checkpoints. Fetch awaits yield to browser input and
// Reader checks cancellation around every RPC; one sequential batch is in flight.
async fn fill_page(app: Shared, mut s: Session, ctx: Context) -> Result<()> {
    s.done = s.cursor.matches == 0;
    s.reader.finish(&ctx).await?;
    s.reader.live()?;
    element(&app, "results").set_text_content(None);
    app.borrow_mut().row_callbacks.clear();
    app.borrow_mut().session = Some(s.clone());
    refresh(&app);
    while !s.done && s.rows.len() < s.profile.page_size {
        s.reader.live()?;
        let (rows, next) = ranked_page(&s, &ctx).await?;
        s.reader.finish(&ctx).await?;
        s.reader.live()?;
        s.rows = rows;
        s.cursor = next;
        s.done = next.matches == 0;
        app.borrow_mut().session = Some(s.clone());
        // Only progress text changes during collection. Result controls mount
        // once at completion, or on explicit cancellation/failure.
        refresh(&app);
    }
    hydrate(&mut s).await?;
    s.reader.finish(&ctx).await?;
    s.reader.live()?;
    app.borrow_mut().session = Some(s);
    render_rows(&app);
    Ok(())
}
async fn read_rows(
    s: &Session,
    c: &Context,
    topic: &str,
    count: Uint256,
    offset: Uint256,
    limit: usize,
) -> Result<Vec<Row>> {
    let args = format!(
        "{}{}{}",
        &topic[2..],
        offset.abi(),
        Uint256::from_u64(limit as u64).abi()
    );
    let keys = decode_page(
        &s.reader
            .call(
                c,
                &s.profile.access.deployment.index.address,
                "listedPage(bytes32,uint256,uint256)",
                &args,
            )
            .await?,
        limit,
    )
    .map_err(|e| e.0)?;
    let mut end = offset;
    for _ in &keys {
        end = increment(end).map_err(|e| e.0)?
    }
    if end > count || (keys.len() != limit && end != count) || offset >= count && !keys.is_empty() {
        return Err("INVALID_REGISTRY_PAGE");
    }
    let mut rows = Vec::new();
    for key in keys {
        let binding = persistent_binding(s, c, &key, topic).await?;
        membership(s, c, &binding, topic).await?;
        rows.push(Row {
            entry: key,
            topic: topic.into(),
            binding,
            matched: Vec::new(),
            metadata: None,
            error: None,
            link: None,
            checked: None,
        });
    }
    Ok(rows)
}

// Exhaust each higher score before emitting a lower score, across every page.
// Ties follow topic/index order at the same canonical block. Repeated passes
// avoid an unbounded result cache; each action examines at most 24 candidates.
async fn ranked_page(s: &Session, c: &Context) -> Result<(Vec<Row>, RankCursor)> {
    let mut cursor = s.cursor;
    let mut budget = 24usize;
    let mut rows = s.rows.clone();
    while cursor.matches > 0 && budget > 0 && rows.len() < s.profile.page_size {
        let mut skip = cursor.offset;
        for index in 0..s.query.topics.len() {
            let count = s.counts[index];
            if skip >= count {
                skip -= count;
                continue;
            }
            let topic = &s.query.topics[index];
            while skip < count && budget > 0 && rows.len() < s.profile.page_size {
                let take = (count - skip).min(budget.min(s.profile.page_size - rows.len()) as u64)
                    as usize;
                let candidates = read_rows(
                    s,
                    c,
                    topic,
                    Uint256::from_u64(count),
                    Uint256::from_u64(skip),
                    take,
                )
                .await?;
                for mut row in candidates {
                    cursor.offset = cursor.offset.checked_add(1).ok_or("INVALID_SEARCH_LIMIT")?;
                    let mut duplicate = false;
                    for (other_index, other) in s.query.topics.iter().enumerate() {
                        if other_index == index
                            || (s.counts[other_index] > 0
                                && topic_matches(s, c, &row.binding, other).await?)
                        {
                            if other_index < index {
                                duplicate = true;
                                break;
                            }
                            row.matched.push(s.query.names[other_index].clone());
                        }
                    }
                    // Each claim appears only in its first matching topic index.
                    if !duplicate && row.matched.len() == cursor.matches {
                        rows.push(row);
                    }
                }
                budget -= take;
                skip += take as u64;
            }
            if budget == 0 || rows.len() == s.profile.page_size {
                break;
            }
            skip = 0;
        }
        if cursor.offset == s.count {
            cursor.matches -= 1;
            cursor.offset = 0;
        }
    }
    Ok((rows, cursor))
}

async fn topic_matches(s: &Session, c: &Context, binding: &Binding, topic: &str) -> Result<bool> {
    let args = format!("{}{}", &binding.claim[2..], &topic[2..]);
    if !decode_bool(
        &s.reader
            .call(
                c,
                &s.profile.access.deployment.index.address,
                "isListed(bytes32,bytes32)",
                &args,
            )
            .await?,
    )
    .map_err(|e| e.0)?
    {
        return Ok(false);
    }
    let key = pair_hash(&binding.claim, topic).map_err(|e| e.0)?;
    let current = persistent_binding(s, c, &key, topic).await?;
    membership(s, c, &current, topic).await?;
    Ok(current.content == binding.content && current.metadata == binding.metadata)
}
async fn persistent_binding(s: &Session, c: &Context, key: &str, topic: &str) -> Result<Binding> {
    let d = &s.profile.access.deployment;
    let raw = s
        .reader
        .call(c, &d.index.address, "originOf(bytes32)", &key[2..])
        .await?;
    let origin = swarm_core::versioning::decode_origin(d, &raw).map_err(|e| e.0)?;
    let p = s.reader.version_at(c, &origin.moderation).await?;
    let case = decode_case(
        &s.reader
            .call(
                c,
                &origin.moderation,
                "caseInfo(uint256)",
                &origin.case_id.abi(),
            )
            .await?,
    )
    .map_err(|e| e.0)?;
    let topics = decode_topics(
        &s.reader
            .call(
                c,
                &origin.moderation,
                "topicsOf(uint256)",
                &origin.case_id.abi(),
            )
            .await?,
    )
    .map_err(|e| e.0)?;
    let family = d.persistent.as_ref().ok_or("INVALID_VERSION_PROFILE")?;
    let args = swarm_core::versioning::registration_args(&origin.moderation, origin.case_id)
        .map_err(|e| e.0)?;
    let raw = s
        .reader
        .call(
            c,
            &family.authority.address,
            "registration(address,uint256)",
            &args,
        )
        .await?;
    swarm_core::versioning::verify_registration(&p.deployment, &case, &raw).map_err(|e| e.0)?;
    let mut b = candidate(origin.case_id, &case, topics)
        .map_err(|e| e.0)?
        .ok_or("UNRESOLVED_ENTRY")?;
    if !b.topics.iter().any(|t| t == topic) || pair_hash(&b.claim, topic).map_err(|e| e.0)? != key {
        return Err("ENTRY_VERSION_MISMATCH");
    }
    b.origin = Some(origin);
    Ok(b)
}
async fn membership(s: &Session, c: &Context, b: &Binding, topic: &str) -> Result<()> {
    let args = format!("{}{}", &b.claim[2..], &topic[2..]);
    if !decode_bool(
        &s.reader
            .call(
                c,
                &s.profile.access.deployment.index.address,
                "isListed(bytes32,bytes32)",
                &args,
            )
            .await?,
    )
    .map_err(|e| e.0)?
    {
        return Err("ENTRY_NO_LONGER_LISTED");
    }
    verify_entry(
        &s.reader
            .call(
                c,
                &s.profile.access.deployment.index.address,
                "entryOf(bytes32,bytes32)",
                &args,
            )
            .await?,
    )
    .map_err(|e| e.0)
}
async fn read_metadata(s: &Session, b: &Binding) -> Result<Metadata> {
    s.reader.live()?;
    if Uint256::hex(&b.content).map_err(|e| e.0)? == Uint256::ZERO
        || Uint256::hex(&b.metadata).map_err(|e| e.0)? == Uint256::ZERO
    {
        return Err("UNUSABLE_REFERENCES");
    }
    let reader = s.reader.clone();
    let notice = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.get_element_by_id("notice"));
    let data = crate::browser::transport::read_swarm_resource(
        &s.profile.access,
        &b.metadata,
        move || reader.live().is_ok(),
        move |message| {
            if let Some(notice) = &notice {
                notice.set_text_content(Some(&message));
            }
        },
    )
    .await?;
    s.reader.live()?;
    parse_metadata(&data, &b.metadata, &b.topics).map_err(|e| e.0)
}
async fn hydrate(s: &mut Session) -> Result<()> {
    let lo = 0;
    let hi = (lo + s.profile.page_size).min(s.rows.len());
    use futures_util::StreamExt;
    let entries: Vec<_> = (lo..hi).map(|i| (i, s.rows[i].binding.clone())).collect();
    let source = &*s;
    let results = futures_util::stream::iter(entries)
        .map(|(i, binding)| async move { (i, read_metadata(source, &binding).await) })
        .buffer_unordered(2)
        .collect::<Vec<_>>()
        .await;
    s.reader.live()?;
    for (i, result) in results {
        match result {
            Ok(m) => {
                s.rows[i].metadata = Some(m);
                s.rows[i].error = None
            }
            Err("CANCELLED") => return Err("CANCELLED"),
            Err(e) => {
                s.rows[i].error = Some(e);
                s.rows[i].metadata = None;
                s.rows[i].link = None;
                s.rows[i].checked = None
            }
        }
    }
    Ok(())
}
async fn page(app: Shared, forward: bool) -> Result<()> {
    let mut s = app.borrow().session.clone().ok_or("SEARCH_FIRST")?;
    if s.blocked {
        return Err("INCOMPLETE_SEARCH_RESULT");
    }
    let ctx = s.reader.begin(Some(&s.ctx)).await?;
    if forward {
        if s.done {
            return Err("NO_NEXT_PAGE");
        }
        // Cancellation or a failed read resumes the same partial page.
        if s.rows.len() == s.profile.page_size {
            if s.previous.len() == 64 {
                s.previous.pop_front();
            }
            s.previous.push_back((s.page, s.page_start));
            s.page = s.page.checked_add(1).ok_or("INVALID_SEARCH_LIMIT")?;
            s.page_start = s.cursor;
            s.rows.clear();
        }
    } else {
        let (number, start) = s.previous.pop_back().ok_or("NO_PREVIOUS_PAGE")?;
        s.page = number;
        s.page_start = start;
        s.cursor = start;
        s.rows.clear();
    }
    fill_page(app, s, ctx).await
}
async fn retry(app: Shared) -> Result<()> {
    let mut s = app.borrow().session.clone().ok_or("SEARCH_FIRST")?;
    if s.blocked {
        return Err("INCOMPLETE_SEARCH_RESULT");
    }
    s.reader.begin(Some(&s.ctx)).await?;
    hydrate(&mut s).await?;
    s.reader.finish(&s.ctx).await?;
    s.reader.live()?;
    app.borrow_mut().session = Some(s);
    render_rows(&app);
    Ok(())
}
async fn open(app: Shared, index: usize) -> Result<()> {
    let mut s = app.borrow().session.clone().ok_or("SEARCH_FIRST")?;
    let row = s.rows.get(index).ok_or("INVALID_ROW")?.clone();
    if s.blocked {
        return Err("INCOMPLETE_SEARCH_RESULT");
    }
    let b = row.binding.clone();
    let ctx = s.reader.begin(None).await?;
    if persistent_binding(&s, &ctx, &row.entry, &row.topic).await? != b {
        return Err("ENTRY_CONTEXT_CHANGED");
    }
    if let Err(error) = membership(&s, &ctx, &b, &row.topic).await {
        if error == "ENTRY_NO_LONGER_LISTED" {
            s.reader.finish(&ctx).await?;
            s.reader.live()?;
            s.rows[index].checked = Some((ctx.source.clone(), js_sys::Date::now()));
            app.borrow_mut().session = Some(s);
        }
        return Err(error);
    }
    let metadata = read_metadata(&s, &b).await?;
    let origin = crate::browser::application_origin()?;
    let link = separate_content_url(
        &s.profile.content_gateway,
        &s.profile.access.content_path,
        &b.content,
        &origin,
    )
    .map_err(|e| e.0)?;
    s.reader.finish(&ctx).await?;
    s.reader.live()?;
    s.rows[index].metadata = Some(metadata);
    s.rows[index].link = Some(link);
    s.rows[index].error = None;
    s.rows[index].checked = Some((ctx.source.clone(), js_sys::Date::now()));
    app.borrow_mut().session = Some(s);
    update_row(&app, index);
    Ok(())
}

pub fn start_search() -> std::result::Result<(), JsValue> {
    crate::browser::application_origin().map_err(JsValue::from_str)?;
    let document = web_sys::window()
        .ok_or_else(|| JsValue::from_str("WINDOW_UNAVAILABLE"))?
        .document()
        .ok_or_else(|| JsValue::from_str("DOCUMENT_UNAVAILABLE"))?;
    let app = Rc::new(RefCell::new(App {
        document,
        generation: Rc::new(Cell::new(0)),
        focus_revision: Rc::new(Cell::new(0)),
        profile: None,
        session: None,
        last_query: None,
        busy: None,
        row_callbacks: Vec::new(),
    }));
    bind_focus_intent(&app)?;
    button(&app, "search", launch_query)?;
    event(&app, "topic", "input", |a| {
        text(&a, "topic-feedback", "");
        let _ = element(&a, "topic").remove_attribute("aria-invalid");
        refresh(&a);
    })?;
    // A key handler avoids form navigation: the static site's CSP forbids form actions.
    let a = app.clone();
    let enter =
        Closure::<dyn FnMut(web_sys::KeyboardEvent)>::new(move |e: web_sys::KeyboardEvent| {
            if e.key() == "Enter" && (e.ctrl_key() || e.meta_key()) && !e.is_composing() {
                e.prevent_default();
                launch_query(a.clone());
            }
        });
    element(&app, "topic")
        .add_event_listener_with_callback("keydown", enter.as_ref().unchecked_ref())?;
    enter.forget();
    button(&app, "previous", |a| {
        start_work(a, Task::Page, |a| page(a, false))
    })?;
    button(&app, "next", |a| {
        start_work(a, Task::Page, |a| page(a, true))
    })?;
    button(&app, "retry", |a| start_work(a, Task::Metadata, retry))?;
    button(&app, "cancel", |a| cancel(&a))?;
    button(&app, "fresh", |a| {
        let query = a.borrow().last_query.clone();
        if let Some(q) = query {
            launch_spec(a, q);
        }
    })?;
    setup::official(&app).map_err(JsValue::from_str)?;
    text(&app, "boot", "");
    refresh(&app);
    Ok(())
}
