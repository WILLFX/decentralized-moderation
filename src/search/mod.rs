//! Read-only reader journey. No wallet, transaction or private storage API.
mod discovery;
mod reader;
mod setup;
mod view;
use crate::browser::BrowserResult as Result;
use reader::{Context, Reader};
use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, VecDeque},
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
enum Description {
    Queued,
    Loading,
    Ready(Rc<Metadata>),
    Unavailable,
}
#[derive(Clone)]
struct Row {
    related: bool,
    entry: String,
    topic: String,
    binding: Binding,
    matched: Vec<String>,
    approvals: Vec<(String, String)>,
    description: Description,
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
    related: bool,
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
    related: Rc<Vec<discovery::Topic>>,
    // Unscored tail of one listedPage, starting at the related cursor.
    pending_keys: VecDeque<String>,
    // Scores at the pinned block only. Never store hydrated metadata or links here.
    scores: BTreeMap<(usize, String), Option<Rc<Row>>>,
    vocabulary_available: bool,
    exact_count: u64,
    related_count: Option<u64>,
    counts: Vec<u64>,
}
impl Session {
    fn count(&self) -> u64 {
        if self.cursor.related {
            self.related_count.unwrap_or(0)
        } else {
            self.exact_count
        }
    }
    fn exact_remaining(&self) -> bool {
        !self.cursor.related && self.cursor.matches != 0
    }
    fn done(&self) -> bool {
        self.cursor.matches == 0 && (self.cursor.related || self.related.is_empty())
    }
}
enum Ahead {
    Idle,
    Reading,
    Ready(Box<Session>),
    Interrupted(Box<Session>),
    Incomplete,
}
#[derive(Clone, Copy, PartialEq)]
enum Task {
    Search,
    Page,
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
    discovery_epoch: Rc<Cell<u64>>,
    page_epoch: Rc<Cell<u64>>,
    ahead: Ahead,
    row_callbacks: Vec<Closure<dyn FnMut(web_sys::Event)>>,
}
type Shared = Rc<RefCell<App>>;
impl App {
    fn stop_descriptions(&self) {
        self.page_epoch.set(self.page_epoch.get().wrapping_add(1));
    }
    fn stop_discovery(&mut self, state: Ahead) {
        self.discovery_epoch
            .set(self.discovery_epoch.get().wrapping_add(1));
        self.ahead = state;
    }
}
fn element(app: &Shared, id: &str) -> web_sys::Element {
    app.borrow()
        .document
        .get_element_by_id(id)
        .expect("static search element")
}
fn invalidate(app: &Shared) {
    let mut a = app.borrow_mut();
    a.stop_discovery(Ahead::Idle);
    a.generation.set(a.generation.get().wrapping_add(1));
    a.stop_descriptions();
    a.session = None;
    a.last_query = None;
    a.row_callbacks.clear();
    a.busy = None;
    drop(a);
    element(app, "results").set_text_content(None);
    text(app, "search-error", "");
    refresh(app);
}
fn cancel(app: &Shared) {
    let mut a = app.borrow_mut();
    let task = a.busy;
    // Page navigation keeps the old page and its lookahead until a successful swap.
    if !matches!(task, Some(Task::Row(_) | Task::Page)) {
        a.stop_discovery(Ahead::Incomplete);
    }
    let next = a.generation.get().wrapping_add(1);
    a.generation.set(next);
    a.busy = None;
    if let Some(s) = &mut a.session {
        s.reader.expected = next;
    }
    drop(a);
    refresh(app);
    text(
        app,
        "search-error",
        "Read cancelled. Only results already checked are shown.",
    );
    focus(app, "results-heading");
    discover(app);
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
    if matches!(busy, Some(Task::Row(_))) || matches!(task, Task::Row(_) | Task::Page) {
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
        }
        refresh(&app);
        let still_owns_focus = app.borrow().focus_revision.get() == focus_revision;
        if still_owns_focus
            && ((succeeded && matches!(task, Task::Search | Task::Page))
                || app.borrow().session.as_ref().is_some_and(|s| s.blocked))
        {
            focus(&app, "results-heading");
        }
        discover(&app);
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
async fn listed_count(reader: &Reader, ctx: &Context, topic: &str) -> Result<u64> {
    let raw = reader
        .index(ctx, "listedCount(bytes32)", &topic[2..])
        .await?;
    Uint256::hex(&raw).and_then(|n| n.as_u64()).map_err(|e| e.0)
}
fn total(counts: &[u64]) -> Result<u64> {
    counts.iter().try_fold(0u64, |sum, n| {
        sum.checked_add(*n).ok_or("INVALID_SEARCH_LIMIT")
    })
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
        counts.push(listed_count(&reader, &ctx, topic).await?);
    }
    let related = discovery::expand(&query);
    let cursor = RankCursor {
        related: false,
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
        vocabulary_available: related.is_some(),
        related: Rc::new(related.unwrap_or_default()),
        pending_keys: VecDeque::new(),
        scores: BTreeMap::new(),
        exact_count: total(&counts)?,
        related_count: None,
        counts,
    };
    s.reader.finish(&ctx).await?;
    s.reader.live()?;
    app.borrow_mut().session = Some(s);
    Ok(())
}

// Count every approved expression once, only after literal results. Empty
// indexes cost one read but no per-claim checks. Keep the same source block.
async fn begin_related(s: &mut Session, ctx: &Context) -> Result<()> {
    let first = s.query.topics.len();
    if s.related_count.is_none() {
        while s.counts.len() - first < s.related.len() {
            let start = s.counts.len() - first;
            let mut batch = Vec::new();
            for topic in s.related.iter().skip(start).take(SCAN_BATCH) {
                batch.push(listed_count(&s.reader, ctx, &topic.key).await?);
            }
            s.reader.finish(ctx).await?;
            s.counts.extend(batch);
            if s.counts.len() - first < s.related.len() {
                yield_discovery(&s.reader, ctx).await?;
            }
        }
        s.related_count = Some(total(&s.counts[first..])?);
    }
    let mut interests = [false; 5];
    for (topic, &count) in s.related.iter().zip(&s.counts[first..]) {
        if count != 0 {
            for (i, _) in &topic.reasons {
                interests[*i] = true;
            }
        }
    }
    s.cursor = RankCursor {
        related: true,
        matches: interests.into_iter().filter(|x| *x).count(),
        offset: 0,
    };
    Ok(())
}

// Finish a candidate atomically even if its evidence crosses this threshold.
const CALL_BUDGET: usize = 192;
const SCAN_BATCH: usize = 24;

async fn yield_discovery(reader: &Reader, ctx: &Context) -> Result<()> {
    loop {
        reader.live()?;
        reader::wait(350).await?;
        reader.live()?;
        if !web_sys::window()
            .and_then(|w| w.document())
            .is_some_and(|d| d.hidden())
        {
            ctx.calls.set(0);
            return Ok(());
        }
    }
}

// A query owns this read, independent of the selected card. Keep at most
// one unseen result. Never replace the foreground session with this clone.
async fn look_ahead(s: &mut Session) -> Result<()> {
    let ctx = s.ctx.clone();
    ctx.calls.set(0);
    while !s.done() {
        s.reader.live()?;
        if !s.cursor.related && !s.exact_remaining() {
            begin_related(s, &ctx).await?;
            continue;
        }
        // Never advance the saved cursor or consume its pending keys until
        // the entire batch has passed the canonical-block check.
        let mut batch = s.clone();
        let (rows, cursor) = ranked_page(&mut batch, &ctx, 1).await?;
        s.reader.finish(&ctx).await?;
        s.reader.live()?;
        if cursor.matches == s.cursor.matches && cursor.offset == s.cursor.offset {
            return Err("INVALID_REGISTRY_PAGE");
        }
        batch.cursor = cursor;
        batch.rows = rows;
        *s = batch;
        if !s.rows.is_empty() {
            break;
        }
        if !s.done() {
            yield_discovery(&s.reader, &ctx).await?;
        }
    }
    Ok(())
}

impl Session {
    fn advance(&mut self, next: Session) {
        self.counts = next.counts;
        self.related_count = next.related_count;
        self.pending_keys = next.pending_keys;
        self.scores = next.scores;
        self.cursor = next.cursor;
        self.rows.extend(next.rows);
    }
}

fn discover(app: &Shared) {
    let mut a = app.borrow_mut();
    if matches!(a.busy, Some(Task::Search | Task::Page))
        || a.session.as_ref().is_none_or(|s| s.blocked)
    {
        return;
    }
    if let Ahead::Ready(next) = &a.ahead {
        let s = a.session.as_ref().unwrap();
        if !next.rows.is_empty() && s.rows.len() == s.profile.page_size {
            drop(a);
            refresh_summary(app);
            return;
        }
        let Ahead::Ready(next) = std::mem::replace(&mut a.ahead, Ahead::Idle) else {
            unreachable!()
        };
        a.session.as_mut().unwrap().advance(*next);
        drop(a);
        append_rows(app);
        load_descriptions(app);
        a = app.borrow_mut();
    }
    if !matches!(a.ahead, Ahead::Idle) || a.session.as_ref().unwrap().done() {
        return;
    }
    let mut next = a.session.as_ref().unwrap().clone();
    next.rows.clear();
    next.previous.clear();
    next.reader.generation = a.discovery_epoch.clone();
    next.reader.expected = a.discovery_epoch.get();
    drop(a);
    scan(app, next);
}

fn scan(app: &Shared, mut next: Session) {
    app.borrow_mut().ahead = Ahead::Reading;
    refresh_summary(app);
    let app = app.clone();
    spawn_local(async move {
        let result = look_ahead(&mut next).await;
        if next.reader.live().is_err() {
            return;
        }
        match result {
            Ok(()) => {
                app.borrow_mut().ahead = Ahead::Ready(Box::new(next));
                discover(&app);
            }
            Err(code) => {
                app.borrow_mut().ahead = if reader::transient(code) {
                    Ahead::Interrupted(Box::new(next))
                } else {
                    Ahead::Incomplete
                };
                if source_changed(code) {
                    clear_listing_check(&app);
                    show_failure(&app, Task::Page, code);
                    refresh(&app);
                } else if app.borrow().busy.is_none() {
                    refresh_summary(&app);
                }
            }
        }
    });
}

async fn read_keys(
    s: &Session,
    c: &Context,
    topic: &str,
    count: Uint256,
    offset: Uint256,
    limit: usize,
) -> Result<Vec<String>> {
    let args = format!(
        "{}{}{}",
        &topic[2..],
        offset.abi(),
        Uint256::from_u64(limit as u64).abi()
    );
    let keys = decode_page(
        &s.reader
            .index(c, "listedPage(bytes32,uint256,uint256)", &args)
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
    Ok(keys)
}

async fn score(
    s: &Session,
    c: &Context,
    index: usize,
    key: &str,
    topic: &str,
) -> Result<Option<Row>> {
    let binding = persistent_binding(s, c, key, topic).await?;
    membership(s, c, &binding, topic).await?;
    let mut matched = Vec::new();
    let mut approvals = Vec::new();
    let mut interests = [false; 5];
    let exact = s.query.topics.len();
    let keys = s
        .query
        .topics
        .iter()
        .chain(s.related.iter().map(|t| &t.key));
    let limit = if s.cursor.related {
        s.counts.len()
    } else {
        exact
    };
    for (i, other) in keys.take(limit).enumerate() {
        // Earlier indexes own duplicates, including all literal results.
        // Later indexes matter only if they can add a distinct interest.
        let origin = if i == index {
            binding.origin.clone()
        } else {
            if s.counts[i] == 0
                || (s.cursor.related
                    && i > index
                    && s.related[i - exact]
                        .reasons
                        .iter()
                        .all(|(interest, _)| interests[*interest]))
            {
                continue;
            }
            let Some(current) = topic_match(s, c, &binding, other).await? else {
                continue;
            };
            if i < index {
                return Ok(None);
            }
            current.origin
        }
        .ok_or("ENTRY_VERSION_MISMATCH")?;
        // Related interests count towards ranking. The reference belongs to the
        // actual index topic, which can have a different approval from the primary.
        let name = if s.cursor.related {
            let related = &s.related[i - exact];
            for (interest, reason) in &related.reasons {
                if !interests[*interest] {
                    interests[*interest] = true;
                    matched.push(reason.clone());
                }
            }
            &related.name
        } else {
            matched.push(s.query.names[i].clone());
            &s.query.names[i]
        };
        let chain = s.profile.access.deployment.chain_id;
        let id = origin.case_id.to_decimal();
        approvals.push((
            format!("{name} · Case {id}"),
            format!("{chain}:{}:{id}:{other}", origin.moderation),
        ));
    }
    Ok(Some(Row {
        related: s.cursor.related,
        entry: key.into(),
        topic: topic.into(),
        binding,
        matched,
        approvals,
        description: Description::Queued,
        error: None,
        link: None,
        checked: None,
    }))
}

// Exhaust each higher score before emitting a lower score, across every page.
// Ties follow topic/index order at the same canonical block. Repeated passes
// avoid an unbounded result cache; each batch examines at most 24 candidates.
async fn ranked_page(s: &mut Session, c: &Context, limit: usize) -> Result<(Vec<Row>, RankCursor)> {
    let mut cursor = s.cursor;
    let mut budget = SCAN_BATCH;
    let mut rows = s.rows.clone();
    while cursor.matches > 0 && budget > 0 && rows.len() < limit {
        let mut skip = cursor.offset;
        let exact = s.query.topics.len();
        let range = if cursor.related {
            exact..s.counts.len()
        } else {
            0..exact
        };
        for index in range {
            let count = s.counts[index];
            if skip >= count {
                skip -= count;
                continue;
            }
            let topic = if cursor.related {
                &s.related[index - exact].key
            } else {
                &s.query.topics[index]
            };
            while skip < count && budget > 0 && rows.len() < limit {
                // A one-result lookahead should still read a page of keys.
                // Advance only for candidates whose evidence has been checked.
                let mut candidates = if !s.pending_keys.is_empty() {
                    std::mem::take(&mut s.pending_keys)
                } else {
                    let take = (count - skip).min(budget as u64) as usize;
                    read_keys(
                        s,
                        c,
                        topic,
                        Uint256::from_u64(count),
                        Uint256::from_u64(skip),
                        take,
                    )
                    .await?
                    .into()
                };
                while let Some(key) = candidates.pop_front() {
                    let cache_key = (index, key);
                    let row = if let Some(hit) = s.scores.get(&cache_key) {
                        hit.as_deref().cloned()
                    } else {
                        let row = score(s, c, index, &cache_key.1, topic).await?;
                        if s.scores.len() < 48 {
                            s.scores.insert(cache_key, row.clone().map(Rc::new));
                        }
                        row
                    };
                    cursor.offset = cursor.offset.checked_add(1).ok_or("INVALID_SEARCH_LIMIT")?;
                    budget -= 1;
                    skip += 1;
                    if let Some(row) = row.filter(|r| r.matched.len() == cursor.matches) {
                        rows.push(row);
                    }
                    if rows.len() == limit || c.calls.get() >= CALL_BUDGET || budget == 0 {
                        s.pending_keys = candidates;
                        if cursor.offset == s.count() {
                            cursor.matches -= 1;
                            cursor.offset = 0;
                        }
                        return Ok((rows, cursor));
                    }
                }
            }
            if budget == 0 || rows.len() == limit {
                break;
            }
            skip = 0;
        }
        if cursor.offset == s.count() {
            cursor.matches -= 1;
            cursor.offset = 0;
        }
    }
    Ok((rows, cursor))
}

async fn listed(s: &Session, c: &Context, args: &str) -> Result<bool> {
    decode_bool(&s.reader.index(c, "isListed(bytes32,bytes32)", args).await?).map_err(|e| e.0)
}
async fn topic_match(
    s: &Session,
    c: &Context,
    binding: &Binding,
    topic: &str,
) -> Result<Option<Binding>> {
    let args = format!("{}{}", &binding.claim[2..], &topic[2..]);
    if !listed(s, c, &args).await? {
        return Ok(None);
    }
    let key = pair_hash(&binding.claim, topic).map_err(|e| e.0)?;
    let current = persistent_binding(s, c, &key, topic).await?;
    membership(s, c, &current, topic).await?;
    Ok(
        (current.content == binding.content && current.metadata == binding.metadata)
            .then_some(current),
    )
}
async fn persistent_binding(s: &Session, c: &Context, key: &str, topic: &str) -> Result<Binding> {
    let d = &s.profile.access.deployment;
    let raw = s.reader.index(c, "originOf(bytes32)", &key[2..]).await?;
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
    if !listed(s, c, &args).await? {
        return Err("ENTRY_NO_LONGER_LISTED");
    }
    verify_entry(&s.reader.index(c, "entryOf(bytes32,bytes32)", &args).await?).map_err(|e| e.0)
}
async fn read_metadata(source: &Reader, b: &Binding, foreground: bool) -> Result<Metadata> {
    source.live()?;
    if Uint256::hex(&b.content).map_err(|e| e.0)? == Uint256::ZERO
        || Uint256::hex(&b.metadata).map_err(|e| e.0)? == Uint256::ZERO
    {
        return Err("UNUSABLE_REFERENCES");
    }
    let reader = source.clone();
    let notice = web_sys::window()
        .filter(|_| foreground)
        .and_then(|w| w.document())
        .and_then(|d| d.get_element_by_id("notice"));
    let data = crate::browser::transport::read_swarm_resource(
        &source.profile,
        &b.metadata,
        move || reader.live().is_ok(),
        move |message| {
            if let Some(notice) = &notice {
                notice.set_text_content(Some(&message));
            }
        },
    )
    .await?;
    source.live()?;
    parse_metadata(&data, &b.metadata, &b.topics).map_err(|e| e.0)
}
// Descriptions use a separate page lifetime. A late description can only
// populate its own card, never restore a link or replace a listing check.
fn load_descriptions(app: &Shared) {
    let mut a = app.borrow_mut();
    let epoch = a.page_epoch.clone();
    let Some(s) = a.session.as_mut() else { return };
    if s.blocked {
        return;
    }
    let running = s
        .rows
        .iter()
        .filter(|r| matches!(r.description, Description::Loading))
        .count();
    let mut reader = s.reader.clone();
    reader.generation = epoch;
    reader.expected = reader.generation.get();
    for (i, row) in s
        .rows
        .iter_mut()
        .enumerate()
        .filter(|(_, r)| matches!(r.description, Description::Queued))
        .take(2usize.saturating_sub(running))
    {
        row.description = Description::Loading;
        let app = app.clone();
        let binding = row.binding.clone();
        let reader = reader.clone();
        spawn_local(async move {
            let result = read_metadata(&reader, &binding, false).await;
            if reader.live().is_err() {
                return;
            }
            {
                let mut state = app.borrow_mut();
                let Some(s) = state.session.as_mut() else {
                    return;
                };
                if s.blocked {
                    return;
                }
                let Some(row) = s.rows.get_mut(i) else { return };
                if row.binding != binding {
                    return;
                }
                if matches!(row.description, Description::Loading) {
                    row.description = match result {
                        Ok(value) => Description::Ready(Rc::new(value)),
                        Err(_) => Description::Unavailable,
                    };
                }
            }
            update_row(&app, i);
            refresh_summary(&app);
            load_descriptions(&app);
        });
    }
}

async fn page(app: Shared, forward: bool) -> Result<()> {
    let mut s = app.borrow().session.clone().ok_or("SEARCH_FIRST")?;
    if s.blocked {
        return Err("INCOMPLETE_SEARCH_RESULT");
    }
    let ctx = s.reader.begin(Some(&s.ctx)).await?;
    s.reader.finish(&ctx).await?;
    s.reader.live()?;
    s.ctx = ctx;
    s.rows.clear();
    if forward {
        let mut a = app.borrow_mut();
        if !matches!(&a.ahead, Ahead::Ready(next) if !next.rows.is_empty()) {
            return Err("NO_NEXT_PAGE");
        }
        if s.previous.len() == 64 {
            s.previous.pop_front();
        }
        s.previous.push_back((s.page, s.page_start));
        s.page = s.page.checked_add(1).ok_or("INVALID_SEARCH_LIMIT")?;
        s.page_start = s.cursor;
        let Ahead::Ready(next) = std::mem::replace(&mut a.ahead, Ahead::Idle) else {
            unreachable!()
        };
        s.advance(*next);
    } else {
        let (number, start) = s.previous.pop_back().ok_or("NO_PREVIOUS_PAGE")?;
        s.page = number;
        s.page_start = start;
        s.cursor = start;
        s.pending_keys.clear();
        look_ahead(&mut s).await?;
        if s.rows.is_empty() {
            return Err("INVALID_REGISTRY_PAGE");
        }
    }
    {
        let mut a = app.borrow_mut();
        a.stop_discovery(Ahead::Idle);
        a.stop_descriptions();
        a.session = Some(s);
    }
    render_rows(&app);
    load_descriptions(&app);
    Ok(())
}

async fn open(app: Shared, index: usize) -> Result<()> {
    let s = app.borrow().session.clone().ok_or("SEARCH_FIRST")?;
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
            app.borrow_mut().session.as_mut().ok_or("CANCELLED")?.rows[index].checked =
                Some((ctx.source.clone(), js_sys::Date::now()));
        }
        return Err(error);
    }
    let metadata = read_metadata(&s.reader, &b, true).await?;
    let origin = content_origin()?;
    let link = separate_content_url(
        &s.profile.content_gateway,
        &s.profile.access.content_path,
        &b.content,
        &origin,
    )
    .map_err(|e| e.0)?;
    s.reader.finish(&ctx).await?;
    s.reader.live()?;
    {
        let mut a = app.borrow_mut();
        let current = &mut a.session.as_mut().ok_or("CANCELLED")?.rows[index];
        current.description = Description::Ready(Rc::new(metadata));
        current.link = Some(link);
        current.error = None;
        current.checked = Some((ctx.source, js_sys::Date::now()));
    }
    update_row(&app, index);
    Ok(())
}

fn content_origin() -> Result<String> {
    #[cfg(feature = "isolated-search")]
    return Ok(crate::browser::isolated::ORIGIN.into());
    #[cfg(not(feature = "isolated-search"))]
    crate::browser::application_origin()
}

#[cfg(feature = "isolated-search")]
#[wasm_bindgen]
pub fn start_isolated_search(
    event: web_sys::MessageEvent,
    rules: Vec<u8>,
) -> std::result::Result<(), JsValue> {
    crate::browser::isolated::verify(&event, "weeb3:search:read-v1", &rules)?;
    mount()
}

pub fn start_search() -> std::result::Result<(), JsValue> {
    crate::browser::application_origin().map_err(JsValue::from_str)?;
    mount()
}

fn mount() -> std::result::Result<(), JsValue> {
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
        discovery_epoch: Rc::new(Cell::new(0)),
        page_epoch: Rc::new(Cell::new(0)),
        ahead: Ahead::Idle,
        row_callbacks: Vec::new(),
    }));
    bind_focus_intent(&app)?;
    button(&app, "search", launch_query)?;
    event(&app, "topic", "input", |a| {
        invalidate(&a);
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
    button(&app, "retry", |a| {
        if let Some(s) = &mut a.borrow_mut().session {
            for row in &mut s.rows {
                if matches!(row.description, Description::Unavailable) {
                    row.description = Description::Queued;
                }
            }
        }
        load_descriptions(&a);
        refresh(&a);
    })?;
    button(&app, "cancel", |a| cancel(&a))?;
    button(&app, "fresh", |a| {
        if matches!(a.borrow().ahead, Ahead::Interrupted(_)) {
            let paused = std::mem::replace(&mut a.borrow_mut().ahead, Ahead::Idle);
            if let Ahead::Interrupted(next) = paused {
                scan(&a, *next);
                return;
            }
        }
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
