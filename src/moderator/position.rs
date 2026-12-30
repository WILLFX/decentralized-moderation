//! Session-only reading positions. No position carries voting authority.
use super::*;

const PANELS: [&str; 4] = [
    "case-verification",
    "topic-ownership",
    "review-documents",
    "guideline-panel",
];
const NESTED: [&str; 2] = ["guidelines", "removal-topics"];

#[derive(Clone, Copy, Default)]
pub(super) struct Position {
    expanded: [bool; 4],
    page: Option<Anchor>,
    inner: [Option<Anchor>; 2],
}

// A DOM text offset survives changes in wrapping. Store its distance from
// the reading edge as well, so a partial first line stays partially visible.
#[derive(Clone, Copy)]
struct Anchor {
    id: &'static str,
    offset: Option<u32>,
    topic: Option<Uint256>,
    top: f64,
    pixels: i32,
}

fn glyph(e: &web_sys::Element, offset: u32) -> Option<web_sys::DomRect> {
    let node = e.first_child()?;
    let range = web_sys::Range::new().ok()?;
    range.set_start(&node, offset).ok()?;
    range.set_end(&node, offset + 1).ok()?;
    let rect = range.get_bounding_client_rect();
    (rect.height() > 0.).then_some(rect)
}

fn anchor(id: &'static str, edge: f64, text: bool) -> Anchor {
    let e = element(id);
    let top = e.get_bounding_client_rect().top();
    let mut mark = Anchor {
        id,
        offset: None,
        topic: None,
        top: top - edge,
        pixels: e.scroll_top(),
    };
    if id == "removal-topics" && e.child_element_count() > 0 {
        // Status text changes between reads. Keep the row key, not a
        // character offset into the old list or its source block footer.
        if let Some((key, rect)) = topics(&e).find(|(_, rect)| rect.bottom() > edge) {
            mark.topic = Some(key);
            mark.top = rect.top() - edge;
        }
        mark.pixels = 0;
    } else if text && (top < edge || e.scroll_top() > 0) {
        // The application renders each document as one plain text node.
        let mut lo = 0;
        let mut hi = e.text_content().unwrap_or_default().encode_utf16().count() as u32;
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            let Some(rect) = glyph(&e, mid) else { break };
            if rect.bottom() <= edge {
                lo = mid + 1;
            } else {
                mark.offset = Some(mid);
                mark.top = rect.top() - edge;
                hi = mid;
            }
        }
    }
    mark
}

fn topics(e: &web_sys::Element) -> impl Iterator<Item = (Uint256, web_sys::DomRect)> {
    let rows = e.children();
    (0..rows.length()).filter_map(move |i| {
        let row = rows.item(i)?;
        let key = Uint256::hex(&row.get_attribute("data-topic")?).ok()?;
        Some((key, row.get_bounding_client_rect()))
    })
}

fn edge() -> f64 {
    element("review-nav").get_bounding_client_rect().height()
}

type Inner = [Option<Anchor>; 2];

// Closed details can retain a nonzero scrollTop even while their content
// is invisible. Only visible motion can be reader input.
fn visible(e: &web_sys::Element) -> bool {
    e.client_height() > 0 && e.closest("details:not([open])").ok().flatten().is_none()
}

fn visible_positions(mut previous: Inner) -> Inner {
    for (i, id) in NESTED.into_iter().enumerate() {
        let e = element(id);
        if visible(&e) && e.scroll_top() > 0 {
            previous[i] = Some(anchor(id, e.get_bounding_client_rect().top(), true));
        }
    }
    previous
}

fn restore_inner(mark: Anchor) {
    let e = element(mark.id);
    if !visible(&e) {
        return;
    }
    let rect = match mark.topic {
        Some(key) => topics(&e).find(|(k, _)| *k == key).map(|(_, rect)| rect),
        None => mark.offset.and_then(|i| glyph(&e, i)),
    };
    let target = rect.map_or(mark.pixels, |r| {
        let top = if mark.topic.is_some() && mark.top.abs() >= r.height() {
            0.
        } else {
            mark.top
        };
        e.scroll_top() + (r.top() - e.get_bounding_client_rect().top() - top).round() as i32
    });
    if target != e.scroll_top() {
        e.set_scroll_top(target);
    }
}

impl Position {
    fn capture(previous: Inner) -> Self {
        let expanded = PANELS.map(|id| element(id).has_attribute("open"));
        let inner = visible_positions(previous);
        let y = edge();
        let bottom = document()
            .document_element()
            .map_or(y, |e| e.client_height() as f64);
        // Prefer a text passage at the edge. In a gap use the next visible
        // item, falling back to its containing section only if necessary.
        let page = [
            "metadata",
            "metadata-summary",
            "guidelines",
            "removal-topics",
            "case-question",
            "submitted-image-preview",
            "content-link",
            "review-acknowledgements",
            "case-verification",
            "topic-ownership",
            "guideline-panel",
            "review-documents",
            "removal-review",
        ]
        .into_iter()
        .filter_map(|id| {
            let rect = element(id).get_bounding_client_rect();
            if rect.height() == 0. || rect.bottom() <= y || rect.top() >= bottom {
                return None;
            }
            let container = PANELS.contains(&id) || id == "removal-review";
            Some((id, (container, (rect.top() - y).max(0.).round() as i32)))
        })
        .min_by_key(|(_, priority)| *priority)
        .map(|(id, _)| anchor(id, y, id == "metadata"));
        Self {
            expanded,
            page,
            inner,
        }
    }

    pub(super) fn update(&mut self, next: Self, reading: &Reading, ownership: bool) {
        self.expanded = next.expanded;
        let review = reading.review.as_ref();
        let guidelines = review.is_some_and(|v| v.guidelines_text.is_some());
        let metadata = review.is_some_and(|v| v.metadata.is_some());
        if guidelines {
            self.inner[0] = next.inner[0];
        }
        if ownership {
            self.inner[1] = next.inner[1];
        }
        if let Some(mark) = next.page {
            let available = match mark.id {
                "guidelines" | "guideline-panel" => guidelines,
                "metadata" | "metadata-summary" | "submitted-image-preview" => metadata,
                "removal-topics" | "topic-ownership" => ownership,
                _ => true,
            };
            if available {
                self.page = Some(mark);
            }
        }
    }

    pub(super) fn expand(&self) {
        for (id, open) in PANELS.into_iter().zip(self.expanded) {
            if open {
                let _ = element(id).set_attribute("open", "");
            } else {
                let _ = element(id).remove_attribute("open");
            }
        }
    }

    fn apply(&self) {
        for mark in self.inner.into_iter().flatten() {
            restore_inner(mark);
        }
        if let Some(mark) = self.page {
            let e = element(mark.id);
            let rect = e.get_bounding_client_rect();
            if rect.height() == 0. {
                return;
            }
            let top = match mark.offset {
                Some(i) => match glyph(&e, i) {
                    Some(r) => r.top(),
                    None => return,
                },
                None => rect.top(),
            };
            let dy = top - edge() - mark.top;
            if dy.abs() >= 0.5 {
                web_sys::window().unwrap().scroll_by_with_x_and_y(0., dy);
            }
        }
    }
}

type Offsets = (i32, [i32; 2]);

fn offsets() -> Offsets {
    let y = web_sys::window().unwrap().scroll_y().unwrap_or_default();
    (
        y.round() as i32,
        NESTED.map(|id| {
            let e = element(id);
            if visible(&e) {
                e.scroll_top()
            } else {
                0
            }
        }),
    )
}

#[derive(Default, Clone, Copy)]
enum Phase {
    #[default]
    Idle,
    Checking(Offsets),
    Settling(Offsets, Position, f64),
}

#[derive(Default)]
pub(super) struct Restore {
    phase: Cell<Phase>,
    folded: Cell<Inner>,
    observer: RefCell<Option<web_sys::ResizeObserver>>,
}

impl Restore {
    pub(super) fn capture(&self) -> Position {
        Position::capture(self.folded.get())
    }

    pub(super) fn stop(&self) {
        self.phase.set(Phase::Idle);
        if let Some(observer) = self.observer.borrow().as_ref() {
            observer.disconnect();
        }
    }

    pub(super) fn invalidate(&self) {
        self.stop();
        self.folded.set(Default::default());
    }

    pub(super) fn begin(&self) {
        self.invalidate();
        // Focusing a heading that already has focus does not scroll it into
        // view. Start the new lookup at its heading, before accepting input.
        let top = element("case-title").get_bounding_client_rect().top();
        if top < edge() {
            web_sys::window()
                .unwrap()
                .scroll_by_with_x_and_y(0., top - edge());
        }
        self.arm();
    }

    pub(super) fn arm(&self) {
        self.stop();
        self.phase.set(Phase::Checking(offsets()));
    }

    fn moved(&self) -> bool {
        match self.phase.get() {
            Phase::Idle => false,
            Phase::Checking(at) | Phase::Settling(at, _, _) => at != offsets(),
        }
    }
}

fn readable(c: &State) -> bool {
    c.journey.view == journey::View::Case
        && !c.journey.returned
        && !c.case_needs_review
        && !c.reading_only
        && !document().hidden()
        && c.reading.is_some()
        && c.selected
            .as_ref()
            .is_none_or(|e| c.case_current && !review_finished(&e.snapshot))
}

fn automatic(c: &State) -> bool {
    readable(c) && c.journey.support.is_none()
}

// A browser may retain the last owner's scrollTop while a panel is
// closed. On opening, start at the top unless this review has a mark.
pub(super) fn reset_visible() {
    for e in NESTED.map(element) {
        if visible(&e) && e.scroll_top() != 0 {
            e.set_scroll_top(0);
        }
    }
}

// Apply an explicit open synchronously. No queued toggle can later override
// a scroll. Both the parent and the nested summary use the same handoff.
pub(super) fn panel(c: &State, id: &str, open: bool) {
    let panel = element(id);
    if panel.has_attribute("open") == open {
        return;
    }
    let tracker = &c.restore;
    tracker.stop();
    // Explicit reading is safe during inline recovery. Automatic corrections
    // remain suspended until the moderator leaves support.
    let allowed = readable(c)
        && (c.journey.support.is_none()
            || (!c.journey.maintenance && c.journey.support == Some(journey::Support::Recovery)));
    let mut saved = tracker.folded.get();
    if open {
        let _ = panel.set_attribute("open", "");
        for (name, slot) in NESTED.into_iter().zip(&mut saved) {
            let child = element(name);
            if panel.contains(Some(&child)) && visible(&child) {
                if let Some(mark) = slot.filter(|_| allowed) {
                    restore_inner(mark);
                    *slot = None;
                } else if child.scroll_top() != 0 {
                    child.set_scroll_top(0);
                }
            }
        }
    } else {
        if allowed {
            saved = visible_positions(saved);
        }
        let _ = panel.remove_attribute("open");
    }
    tracker.folded.set(saved);
}

// Compare the actual scroll offsets before every write. Scroll events can
// arrive after a document completes or a resize callback runs.
pub(super) fn adjust(app: &App) {
    let c = &app.controls;
    let tracker = &c.restore;
    let Phase::Settling(_, mark, started) = tracker.phase.get() else {
        return;
    };
    let age = js_sys::Date::now() - started;
    if age >= 30_000. || tracker.moved() || !automatic(c) {
        tracker.stop();
        return;
    }
    mark.apply();
    if age >= 650. && settled(c) {
        tracker.stop();
    } else {
        tracker.phase.set(Phase::Settling(offsets(), mark, started));
    }
}

fn settled(c: &State) -> bool {
    !c.review_loading && !element("submitted-image-preview").has_attribute("aria-busy")
}

pub(super) fn start(app: &Rc<RefCell<App>>, mark: Position) {
    let a = app.borrow();
    let c = &a.controls;
    let tracker = &c.restore;
    if !matches!(tracker.phase.get(), Phase::Checking(_)) {
        return;
    }
    if tracker.moved() || !automatic(c) {
        tracker.stop();
        return;
    }
    mark.expand();
    reset_visible();
    // Keep only marks awaiting an explicit open. A visible document can
    // subsequently be scrolled to the beginning without reviving an old mark.
    tracker.folded.set(
        mark.inner
            .map(|slot| slot.filter(|m| !visible(&element(m.id)))),
    );
    tracker
        .phase
        .set(Phase::Settling(offsets(), mark, js_sys::Date::now()));
    if let Some(observer) = tracker.observer.borrow().as_ref() {
        for id in ["review-documents", "removal-review"] {
            observer.observe(&element(id));
        }
    }
    adjust(&a);
    // Allow the initial layout to settle. Only a pending document or
    // image can extend this period, and never past the hard cutoff.
    for ms in [650, 30_000] {
        let weak = Rc::downgrade(app);
        let epoch = c.case_epoch.get();
        let finish = Closure::once_into_js(move || {
            let Some(app) = weak.upgrade() else { return };
            let a = app.borrow();
            let c = &a.controls;
            if c.case_epoch.get() == epoch && (ms == 30_000 || settled(c)) {
                c.restore.stop();
            }
        });
        let _ = web_sys::window()
            .unwrap()
            .set_timeout_with_callback_and_timeout_and_arguments_0(finish.unchecked_ref(), ms);
    }
}

pub(super) fn install(app: &Rc<RefCell<App>>) {
    let tracker = app.borrow().controls.restore.clone();
    let weak = Rc::downgrade(app);
    let resize = Closure::<dyn FnMut()>::new(move || {
        if let Some(a) = weak.upgrade() {
            adjust(&a.borrow());
        }
    });
    if let Ok(observer) = web_sys::ResizeObserver::new(resize.as_ref().unchecked_ref()) {
        tracker.observer.replace(Some(observer));
        resize.forget();
    }

    for event in ["load", "error"] {
        let weak = Rc::downgrade(app);
        let loaded = Closure::<dyn FnMut()>::new(move || {
            if !element("submitted-image").has_attribute("src") {
                return;
            }
            let _ = element("submitted-image-preview").remove_attribute("aria-busy");
            if let Some(app) = weak.upgrade() {
                adjust(&app.borrow());
            }
        });
        element("submitted-image")
            .add_event_listener_with_callback(event, loaded.as_ref().unchecked_ref())
            .unwrap();
        loaded.forget();
    }

    for id in ["review-documents", "guideline-panel", "topic-ownership"] {
        let weak = Rc::downgrade(app);
        let click = Closure::<dyn FnMut(web_sys::Event)>::new(move |event: web_sys::Event| {
            let Some(a) = weak.upgrade() else { return };
            if event.default_prevented() {
                return;
            }
            event.prevent_default();
            panel(&a.borrow().controls, id, !element(id).has_attribute("open"));
        });
        element(id)
            .query_selector("summary")
            .unwrap()
            .unwrap()
            .add_event_listener_with_callback("click", click.as_ref().unchecked_ref())
            .unwrap();
        click.forget();
    }
    let cancel = Closure::<dyn FnMut(web_sys::Event)>::new(move |event: web_sys::Event| {
        if !matches!(tracker.phase.get(), Phase::Idle)
            && (event.type_() != "scroll" || tracker.moved())
        {
            tracker.stop();
        }
    });
    for event in [
        "wheel",
        "touchmove",
        "pointerdown",
        "keydown",
        "scroll",
        "visibilitychange",
    ] {
        document()
            .add_event_listener_with_callback_and_bool(event, cancel.as_ref().unchecked_ref(), true)
            .unwrap();
    }
    cancel.forget();
}
