//! The journal owns outcomes. Only a fresh registry read can establish membership.
use super::*;
use crate::moderator::requests::{self, Family, Request};

// One row per custody registry. Case versions sharing custody share the row.
struct Earlier {
    label: &'static str,
    profile: ModeratorProfile,
    evidence: Option<Result<ModeratorEvidence>>,
}

fn registries() -> Result<Vec<Earlier>> {
    let mut seen = BTreeSet::new();
    let mut rows = Vec::new();
    for (label, profile) in crate::browser::official::profiles()? {
        let d = &profile.deployment;
        if d.chain_id == 10200
            && seen.insert(d.stakes.address.to_lowercase())
            && !profile.purpose.is_standard()
        {
            rows.push(Earlier {
                label,
                profile,
                evidence: None,
            });
        }
    }
    Ok(rows)
}

pub(super) fn mount_history(app: &Rc<RefCell<App>>) {
    let list = element("earlier-list");
    for (i, _) in registries()
        .expect("bundled official identities")
        .iter()
        .enumerate()
    {
        let card = document().create_element("article").unwrap();
        card.set_id(&format!("previous-{i}"));
        card.set_inner_html(&format!(
            r#"<h4 id="deposit-{i}"></h4><p id="condition-{i}"></p>
            <details><summary>Registry and token</summary><p id="addresses-{i}"></p></details>
            <button type="button" class="secondary" id="return-{i}" hidden></button>"#
        ));
        list.append_child(&card).unwrap();
        bind(
            app.clone(),
            &format!("return-{i}"),
            Command::Stake("withdraw", Some(i)),
        );
    }
    let state = app.clone();
    let retry = Closure::<dyn FnMut(web_sys::Event)>::new(move |_| {
        if !state.borrow().busy && state.borrow().controls.pending.is_none() {
            discover(&state);
        }
    });
    element("retry-earlier")
        .add_event_listener_with_callback("click", retry.as_ref().unchecked_ref())
        .unwrap();
    retry.forget();
}

pub(super) fn discover(app: &Rc<RefCell<App>>) {
    let Ok(s) = session(app) else { return };
    let mut a = app.borrow_mut();
    let f = &mut a.controls.staking;
    if f.scanning {
        return;
    }
    let Ok(rows) = registries() else {
        text(
            "earlier-status",
            "Previous registries unavailable. Reload to retry.",
        );
        return;
    };
    let floors: Vec<_> = rows
        .iter()
        .enumerate()
        .map(|(i, _)| {
            f.earlier
                .get(i)
                .and_then(|r| r.evidence.as_ref()?.as_ref().ok())
                .map_or(f.floor, |e| f.floor.max(e.source.number))
        })
        .collect();
    f.earlier = rows;
    f.scanning = true;
    f.scan_id = f.scan_id.wrapping_add(1);
    let id = f.scan_id;
    drop(a);
    render_history(&app.borrow());
    let app = app.clone();
    spawn_local(async move {
        for (i, floor) in floors.into_iter().enumerate() {
            if s.current().is_err() {
                return;
            }
            let profile = {
                let a = app.borrow();
                let f = &a.controls.staking;
                if f.scan_id != id {
                    return;
                }
                f.earlier[i].profile.clone()
            };
            if profile
                .deployment
                .stakes
                .address
                .eq_ignore_ascii_case(&s.profile.deployment.stakes.address)
            {
                continue;
            }
            let result = evidence::read_moderator(&profile, &s.voter).await;
            if s.current().is_err() {
                return;
            }
            let mut a = app.borrow_mut();
            let f = &mut a.controls.staking;
            if f.scan_id != id {
                return;
            }
            let value = Some(result.and_then(|e| {
                if e.source.number >= floor {
                    Ok(e)
                } else {
                    Err("STAKE_READ_BEHIND")
                }
            }));
            f.earlier[i].evidence = value;
            drop(a);
            render_history(&app.borrow());
        }
        let mut a = app.borrow_mut();
        if a.controls.staking.scan_id != id {
            return;
        }
        a.controls.staking.scanning = false;
        drop(a);
        // Update the Home summary without rerendering the case or moving focus.
        let a = app.borrow();
        if !a.busy
            && a.controls.pending.is_none()
            && (a.controls.journey.support == Some(journey::Support::Stake)
                || a.controls.journey.view == journey::View::Home)
        {
            render(&a, &journal(&a));
        }
    });
}

pub(super) fn target(
    app: &App,
    earlier: Option<usize>,
) -> Option<(&ModeratorProfile, Option<&ModeratorEvidence>)> {
    if let Some(i) = earlier {
        let row = app.controls.staking.earlier.get(i)?;
        return Some((&row.profile, Some(row.evidence.as_ref()?.as_ref().ok()?)));
    }
    Some((app.profile.as_ref()?, app.controls.moderator.as_ref()))
}

fn available(e: &ModeratorEvidence) -> bool {
    staking_actions(
        &e.moderator,
        e.source.timestamp,
        e.funds.stake_amount,
        e.funds.balance,
        e.funds.allowance,
    )
    .withdraw
}

pub(super) fn withdrawal_profile(app: &App, i: usize) -> Result<ModeratorProfile> {
    let (p, e) = target(app, Some(i)).ok_or("ACTION_UNAVAILABLE")?;
    if !app.controls.journey.maintenance
        || app.controls.journey.support != Some(journey::Support::Stake)
        || p.purpose.is_standard()
        || !e.is_some_and(available)
        || panel_journal(app)?.pending.is_some()
        || requests::blocking(
            p,
            app.wallet
                .account
                .as_deref()
                .ok_or("WALLET_NOT_CONNECTED")?,
        )?
        .is_some()
    {
        return Err("ACTION_UNAVAILABLE");
    }
    Ok(p.clone())
}

// Follow earlier withdrawals through the normal receipt checker. Never make an
// earlier registry's membership or allowance evidence for the selected case.
pub(super) fn panel_journal(app: &App) -> Result<Family> {
    let current = journal(app)?;
    if current.pending.is_some()
        || !app.wallet.connected
        || app.controls.journey.support != Some(journey::Support::Stake)
    {
        return Ok(current);
    }
    let who = app
        .wallet
        .account
        .as_deref()
        .ok_or("WALLET_NOT_CONNECTED")?;
    for row in &app.controls.staking.earlier {
        if let Ok(family) = requests::family(&row.profile, who) {
            if family
                .pending
                .as_ref()
                .is_some_and(|(_, r)| r.action == "withdraw")
            {
                return Ok(family);
            }
        }
    }
    Ok(current)
}

fn render_history(app: &App) {
    let c = &app.controls;
    let f = &c.staking;
    let visible = !f.earlier.is_empty()
        && app.wallet.connected
        && c.journey.maintenance
        && c.journey.support == Some(journey::Support::Stake);
    journey::hidden("earlier-stakes", !visible);
    if !visible {
        return;
    }
    let Some((selected, who)) = app.profile.as_ref().zip(app.wallet.account.as_deref()) else {
        return;
    };
    let mut incomplete = false;
    let mut found = false;
    let blocked = !matches!(panel_journal(app), Ok(Family { pending: None, .. }));
    disabled(
        "retry-earlier",
        app.busy || c.pending.is_some() || f.scanning,
    );
    for (i, row) in f.earlier.iter().enumerate() {
        let p = &row.profile;
        let d = &p.deployment;
        let registry = &d.stakes.address;
        let token = &d.token.address;
        let local = requests::family(p, who);
        let pending = local.as_ref().ok().and_then(|j| j.pending.as_ref());
        let last = local
            .as_ref()
            .ok()
            .and_then(|j| j.last_stake.as_ref())
            .filter(|r| r.action == "withdraw");
        let e = row.evidence.as_ref().and_then(|r| r.as_ref().ok());
        let failed = matches!(row.evidence, Some(Err(_)));
        let skip = registry.eq_ignore_ascii_case(&selected.deployment.stakes.address);
        let show = !skip
            && (failed
                || e.is_some_and(|v| v.moderator.staked)
                || pending.is_some()
                || last.is_some()
                || local.is_err());
        journey::hidden(&format!("previous-{i}"), !show);
        if !show {
            continue;
        }
        incomplete |= failed;
        found |= e.is_some_and(|v| v.moderator.staked);
        let identity = format!(
            "{} · {} …{}",
            row.label,
            if token.eq_ignore_ascii_case(&selected.deployment.token.address) {
                "Same token"
            } else {
                "Different token"
            },
            &token[token.len() - 6..]
        );
        let mut status = String::new();
        let label = match e {
            Some(v) if v.moderator.staked => {
                if available(v) && pending.is_none() && !blocked && local.is_ok() {
                    status.push_str("Available to withdraw. Network gas applies.");
                } else if !available(v) {
                    status = task(v, p, false).1;
                } else if blocked && pending.is_none() {
                    status.push_str("Resolve the pending request before withdrawing.");
                }
                format!("{} staked", amount(v.funds.stake_amount, p))
            }
            Some(_) => "No active stake".into(),
            None if failed => "Stake not verified".into(),
            None => "Checking stake…".into(),
        };
        if let Some((_, r)) = pending {
            if r.action == "withdraw" {
                status.push_str("Withdrawal pending. Use Check transaction above.");
            } else {
                status.push_str(&format!(" {}", requests::summary(r)));
            }
        } else if local.is_err() {
            status.push_str(" Saved transactions unavailable. Reconnect to check.");
        } else if let Some(r) = last {
            status.push_str(&format!(" Saved result: {}", result(r)));
        }
        text(&format!("deposit-{i}"), &format!("{label} · {identity}"));
        text(&format!("condition-{i}"), status.trim());
        let checked = e
            .map(|v| format!(" · Checked at block {}", v.source.number))
            .unwrap_or_default();
        text(
            &format!("addresses-{i}"),
            &format!("Registry {registry} · Token {token}{checked}"),
        );
        let button = format!("return-{i}");
        journey::hidden(&button, !e.is_some_and(available) || pending.is_some());
        disabled(
            &button,
            blocked
                || local.is_err()
                || app.busy
                || c.pending.is_some()
                || !e.is_some_and(available),
        );
        if let Some(v) = e {
            text(
                &button,
                &format!(
                    "Withdraw {} from {}",
                    amount(v.funds.stake_amount, p),
                    row.label
                ),
            );
        }
    }
    journey::hidden("retry-earlier", !incomplete || f.scanning);
    text(
        "earlier-status",
        if f.scanning {
            "Checking previous registries…"
        } else if incomplete {
            "Some previous stakes could not be verified. Retry before relying on this list."
        } else if found {
            "These deposits remain in their original registries. They do not qualify for new cases."
        } else {
            "No other active stakes found in the official registries."
        },
    );
}

struct Watch {
    request: Request,
    candidate: String,
    running: bool,
    rejected_hint: bool,
    message: String,
}

#[derive(Default)]
pub(super) struct Follow {
    earlier: Vec<Earlier>,
    scanning: bool,
    scan_id: u64,
    watches: std::collections::BTreeMap<String, Watch>,
    // Only a receipt verified by this session can constrain its following registry read.
    confirmed: Option<String>,
    floor: u64,
    pub refresh: bool,
    pub reading: bool,
    pub dirty: bool,
    warning: Option<String>,
    generation: u64,
    error: Option<&'static str>,
}
impl Follow {
    fn watch(&self, row: &Request) -> Option<&Watch> {
        self.watches
            .get(&row.contract)
            .filter(|w| w.request.same_submission(row))
    }
    pub fn invalidate_history(&mut self) {
        self.scan_id = self.scan_id.wrapping_add(1);
        self.scanning = false;
        for row in &mut self.earlier {
            row.evidence = None;
        }
    }
    pub fn invalidate(&mut self) {
        self.refresh = true;
        self.reading = false;
        self.generation = self.generation.wrapping_add(1);
    }
    fn reset_request(&mut self, contract: &str) {
        self.invalidate();
        self.watches.remove(contract);
        self.confirmed = None;
        self.warning = None;
    }

    pub fn accepts(&self, source: &SourceBlock) -> bool {
        source.number >= self.floor
    }
}

pub(super) fn name(action: &str) -> &'static str {
    match action {
        "approveStake" => "Token approval",
        "stake" => "Stake deposit",
        "withdraw" => "Withdrawal",
        _ => "Transaction",
    }
}
pub(super) fn result(row: &Request) -> String {
    let verb = match row.resolved_outcome() {
        Some("confirmed") => "confirmed and final",
        Some("cancelled") => "cancelled on chain",
        Some("reverted") => "reverted on chain",
        _ => "not verified",
    };
    format!("{} {verb}.", name(&row.action))
}

pub(super) fn journal(app: &App) -> Result<Family> {
    if !app.wallet.connected {
        return Ok(Family::default());
    }
    requests::family_for_case(
        app.profile.as_ref().ok_or("PROFILE_REQUIRED")?,
        app.wallet
            .account
            .as_deref()
            .ok_or("WALLET_NOT_CONNECTED")?,
        app.controls
            .selected
            .as_ref()
            .map(|e| e.snapshot.case_id.to_decimal()),
    )
}
pub(super) fn pending(app: &App) -> Result<Option<(ModeratorProfile, Request)>> {
    Ok(journal(app)?.pending)
}

pub(super) fn needs_hash(app: &App) -> bool {
    panel_journal(app)
        .ok()
        .and_then(|j| j.pending)
        .is_some_and(|(_, row)| {
            row.staking()
                && row.hash.is_none()
                && app
                    .controls
                    .staking
                    .watch(&row)
                    .is_none_or(|w| w.rejected_hint)
        })
}
pub(super) fn automatic(app: &App, row: &Request) -> bool {
    match app.controls.staking.watch(row) {
        Some(w) => !w.running && !w.rejected_hint,
        None => row.hash.is_some(),
    }
}

pub(super) fn broadcast(app: &mut App, s: &Session, hash: &str, warning: bool) {
    let c = &mut app.controls;
    if !s.profile.purpose.is_standard() {
        c.staking.invalidate_history();
    }
    c.moderator = None;
    c.staking
        .reset_request(&s.profile.deployment.moderation.address);
    if warning {
        c.staking.warning = Some(format!(
            "Keep this hash until the request is verified: {hash}. Do not send again."
        ));
        if let Ok(Some((_, request))) = requests::blocking(&s.profile, &s.voter) {
            if request.staking()
                && request.hash.is_none()
                && request
                    .contract
                    .eq_ignore_ascii_case(&s.profile.deployment.moderation.address)
            {
                c.staking.watches.insert(
                    request.contract.clone(),
                    Watch {
                        request,
                        candidate: hash.into(),
                        rejected_hint: false,
                        running: false,
                        message: "Checking the wallet’s returned hash…".into(),
                    },
                );
            }
        }
    }
}

// Use the existing visible-page timer, without holding the case poll open.
pub(super) fn follow(
    app: &Rc<RefCell<App>>,
    p: ModeratorProfile,
    row: Request,
    revision: u64,
    interaction: u64,
) {
    let Ok(s) = session(app) else {
        return;
    };
    let app = app.clone();
    spawn_local(async move {
        if s.current().is_err() || app.borrow().busy || document().hidden() {
            return;
        }
        let note = check(&app, &s, &p, &row, None).await;
        if s.current().is_err() {
            return;
        }
        if let Ok(message) = note {
            if !app.borrow().busy
                && row
                    .hash
                    .as_ref()
                    .is_some_and(|h| input("receipt-hash").value().eq_ignore_ascii_case(h))
            {
                text("transaction-note", &message);
            }
        }
        if app.borrow().controls.staking.refresh {
            if !p.purpose.is_standard() {
                discover(&app);
            }
            let _ = read(&app, &s).await;
        }
        if s.current().is_ok() {
            if poll_owns_ui(&app, revision, interaction) {
                super::render(&app.borrow());
            } else {
                app.borrow_mut().controls.staking.dirty = true;
            }
        }
    });
}

// The candidate is a session-only lookup hint. The original journal hash, intent,
// nonce and request boundary remain authoritative even when the candidate changes.
pub(super) async fn check(
    app: &Rc<RefCell<App>>,
    s: &Session,
    p: &ModeratorProfile,
    row: &Request,
    supplied: Option<String>,
) -> Result<String> {
    s.current()?;
    let (hash, previous) = {
        let mut a = app.borrow_mut();
        let follow = &mut a.controls.staking;
        let watch = follow.watch(row);

        let previous = watch
            .map(|w| w.candidate.clone())
            .or_else(|| row.hash.clone());
        let hash = supplied
            .filter(|h| !h.is_empty())
            .or_else(|| previous.clone())
            .ok_or("INVALID_TRANSACTION_HASH")?;
        if hash.len() != 66
            || !hash.starts_with("0x")
            || !hash[2..].bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err("INVALID_TRANSACTION_HASH");
        }
        if watch.is_some_and(|w| w.running) {
            // Share the in-flight check. A new hint takes over on the next
            // poll unless this exact request has already reached finality.
            let active = follow
                .watches
                .get_mut(&row.contract)
                .ok_or("CONTEXT_CHANGED")?;
            if active.candidate != hash {
                active.candidate = hash;
                active.rejected_hint = false;
                active.message =
                    "The supplied hash will be checked next. No transaction will be sent.".into();
            }
            return Ok(active.message.clone());
        }
        if !a.controls.start_check(row, &hash) {
            return Err("REQUEST_BUSY_IN_ANOTHER_TAB");
        }
        a.controls.staking.watches.insert(
            row.contract.clone(),
            Watch {
                request: row.clone(),
                candidate: hash.clone(),
                rejected_hint: false,
                running: true,
                message: format!("Checking {}…", requests::label(&row.action)),
            },
        );
        (hash, previous)
    };
    let observed = {
        let (profile, request, tx, live) = (p.clone(), row.clone(), hash.clone(), s.active.clone());
        requests::locked(move || {
            let (p, r, h, current) = (profile.clone(), request.clone(), tx.clone(), live.clone());
            async move {
                if !current()
                    || requests::blocking(&p, &r.voter)?.is_none_or(|(_, saved)| saved != r)
                {
                    return Err("REQUEST_HISTORY_CONFLICT");
                }
                workflow::check_receipt(&p, &h, Some((&r, current.as_ref()))).await
            }
        })
        .await
    };
    s.current()?;
    let mut a = app.borrow_mut();
    let state = &mut a.controls;
    let phase = state.finish_check(row, &hash, &observed);
    let active = state
        .staking
        .watches
        .get_mut(&row.contract)
        .filter(|w| w.running && w.request.same_submission(row))
        .ok_or("CONTEXT_CHANGED")?;
    active.running = false;
    if active.candidate != hash && !matches!(&observed,Ok(receipt) if receipt.block.is_some()) {
        return Ok(active.message.clone());
    }
    let label = name(&row.action);
    let mismatch = matches!(&observed, Err("REQUEST_TRANSACTION_MISMATCH"));
    let message = match observed {
        Ok(workflow::ReceiptResult {
            block: Some(block),
            hash,
            ..
        }) => {
            let saved = requests::load(p, &s.voter)?;
            let done = saved
                .iter()
                .find(|r| {
                    r.same_submission(row)
                        && r.settled
                        && r.resolved_hash.as_deref() == Some(hash.as_str())
                })
                .ok_or("REQUEST_HISTORY_CONFLICT")?;
            if !p.purpose.is_standard() {
                state.staking.invalidate_history();
            }
            state.retries.remove(&row.contract);
            state.staking.reset_request(&row.contract);
            state.staking.floor = state.staking.floor.max(block);
            state.staking.confirmed = Some(hash);
            state.moderator = None;
            if p.deployment
                .stakes
                .address
                .eq_ignore_ascii_case(&s.profile.deployment.stakes.address)
            {
                state.case_current = false;
            }
            return Ok(result(done));
        }
        _ if phase == Check::Mismatch => {
            "That hash does not match the saved request. Check wallet activity before retrying."
                .into()
        }
        _ => format!(
            "{label} · {}",
            state.following(row).ok_or("CONTEXT_CHANGED")?.note
        ),
    };
    // Never keep polling a rejected hint. Only resume a distinct, known hash.
    let fallback = previous
        .filter(|h| h != &hash)
        .or_else(|| row.hash.clone().filter(|h| h != &hash));
    let rejected_hint = mismatch && fallback.is_none();
    state.staking.watches.insert(
        row.contract.clone(),
        Watch {
            request: row.clone(),
            candidate: if mismatch {
                fallback.unwrap_or(hash)
            } else {
                hash
            },
            rejected_hint,
            running: false,
            message: message.clone(),
        },
    );
    Ok(message)
}

// Membership is independent of the availability of any historical transaction.

// Registry reads never take the transaction lock or make the whole app busy.
pub(super) fn refresh(app: Rc<RefCell<App>>) {
    let Ok(s) = session(&app) else {
        return;
    };
    if app.borrow().controls.staking.reading {
        return;
    }
    app.borrow_mut().controls.staking.reading = true;
    text("stake-note", "");
    super::render(&app.borrow());
    spawn_local(async move {
        if s.current().is_err() {
            return;
        }
        let result = read(&app, &s).await;
        if s.current().is_err() || result == Err("CONTEXT_CHANGED") {
            return;
        }
        super::render(&app.borrow());
        if panel_journal(&app.borrow())
            .ok()
            .and_then(|j| j.pending)
            .is_some_and(|(_, r)| r.staking())
        {
            poll_visible(&app);
        }
    });
}

pub(super) async fn read(app: &Rc<RefCell<App>>, s: &Session) -> Result<()> {
    let generation = {
        let mut a = app.borrow_mut();
        let f = &mut a.controls.staking;
        f.reading = true;
        f.generation = f.generation.wrapping_add(1);
        f.generation
    };
    let result = evidence::read_moderator(&s.profile, &s.voter).await;
    s.current()?;
    let mut a = app.borrow_mut();
    let c = &mut a.controls;
    if generation != c.staking.generation {
        return Err("CONTEXT_CHANGED");
    }
    c.staking.refresh = false;
    c.staking.reading = false;
    match result {
        Ok(e) if accepts(c, &e.source) => {
            if c.selected
                .as_ref()
                .is_some_and(|old| old.snapshot.moderator != e.moderator)
            {
                c.case_current = false;
            }
            c.staking.floor = e.source.number;
            c.staking.error = None;
            c.moderator = Some(e);
            Ok(())
        }
        failure => {
            let code = failure.err().unwrap_or("STAKE_READ_BEHIND");
            c.moderator = None;
            c.staking.error = Some(code);
            Err(code)
        }
    }
}
pub(super) fn accepts(c: &State, source: &SourceBlock) -> bool {
    c.staking.accepts(source)
        && c.moderator
            .as_ref()
            .is_none_or(|old| old.source.number <= source.number)
}

fn amount(value: Uint256, p: &ModeratorProfile) -> String {
    p.display
        .as_ref()
        .map(|d| {
            format!(
                "{} {}",
                crate::browser::token_amounts::decimal(value, d.decimals),
                d.symbol
            )
        })
        .unwrap_or_else(|| format!("{value} base units"))
}

pub(super) fn problem(code: &str) -> String {
    match code {
        "RESOURCE_READ_FAILED"|"RESOURCE_UNAVAILABLE"|"RPC_READ_FAILED"|"INVALID_RPC_RESPONSE"=>"Chiado did not return a complete stake check. Select Refresh stake to retry. This check sends no transaction.".into(),
        "STAKE_READ_BEHIND" => {
            "The registry read predates the last verified block. Retry for a newer reading.".into()
        }
        "SOURCE_BLOCK_CHANGED" | "SOURCE_CHAIN_CHANGED" => {
            "The chain changed during this check. Refresh the stake.".into()
        }
        _ => view::error(code),
    }
}

fn task(e: &ModeratorEvidence, p: &ModeratorProfile, withdrawn: bool) -> (String, String) {
    let m = &e.moderator;
    let required = amount(e.funds.stake_amount, p);
    let balance = amount(e.funds.balance, p);
    if m.staked {
        let mut reasons = Vec::new();
        if m.frozen_until > e.source.timestamp {
            reasons.push(format!("Frozen until {}.", moment(m.frozen_until)));
        }
        if m.open_votes > 0 {
            reasons.push(format!("Unsettled votes: {}.", m.open_votes));
        }
        let next = if reasons.is_empty() {
            "Each case checks eligibility separately.".into()
        } else {
            format!("{} Withdrawal is blocked.", reasons.join(" "))
        };
        return (format!("{required} staked"), next);
    }
    if withdrawn {
        return (
            "Stake withdrawn".into(),
            format!("Current wallet balance: {balance}. You are no longer staked."),
        );
    }
    if !p.purpose.is_standard() {
        return (
            "No stake on this deployment".into(),
            "Only existing work is supported here.".into(),
        );
    }
    let approved = e.funds.allowance >= e.funds.stake_amount;
    let title = if approved {
        "Approved · not yet staked"
    } else {
        "Not staked"
    };
    let next = if e.funds.balance < e.funds.stake_amount {
        format!("{balance} available. You need {required} to stake. Fund this account first.")
    } else if approved {
        format!("Deposit {required} to activate your stake. Network gas applies.")
    } else {
        format!(
            "Approve {required}, then confirm the deposit separately. Both transactions cost gas."
        )
    };
    (title.into(), next)
}

#[derive(Clone, Copy)]
pub(super) enum Return {
    Close,
    Browse,
    Retry,
    Review,
    Resume,
}
pub(super) fn destination(app: &App) -> Return {
    let c = &app.controls;
    if c.journey.support != Some(journey::Support::Stake)
        || !app.wallet.connected
        || c.staking.error.is_some()
        || c.staking.refresh
        || !c
            .moderator
            .as_ref()
            .is_some_and(|e| e.moderator.staked && e.moderator.frozen_until <= e.source.timestamp)
    {
        return Return::Close;
    }
    if c.journey.view == journey::View::Home {
        return Return::Browse;
    }
    let Ok(e) = selected(app) else {
        return Return::Retry;
    };
    let s = &e.snapshot;
    if !s.moderator.staked
        || c.staking.floor > s.source.number
            && c.moderator
                .as_ref()
                .is_some_and(|m| m.moderator != s.moderator)
    {
        return Return::Retry;
    }
    if Uint256::hex(&s.vote.commitment) != Ok(Uint256::ZERO) || !(1..=2).contains(&s.case.phase) {
        return Return::Close;
    }
    if e.stake_established == Some(false) || e.eligibility == Eligibility::NotSelected {
        return Return::Browse;
    }
    if !case_actions(s, e.eligibility).allowed(Action::Commit) {
        return Return::Retry;
    }
    if local_record(app, e).is_ok() {
        return Return::Close;
    }
    if !review_allowed(app, e, 2) {
        Return::Review
    } else {
        Return::Resume
    }
}

pub(super) fn render(app: &App, journal: &Result<Family>) {
    let c = &app.controls;
    render_history(app);
    let panel = c.journey.support == Some(journey::Support::Stake);
    let Some((p, who)) = app
        .profile
        .as_ref()
        .zip(app.wallet.account.as_ref())
        .filter(|_| app.wallet.connected)
    else {
        journey::hidden("home-stake", true);
        text("close-task-support", "Return to task");
        return;
    };
    text(
        "stake-scope",
        if p.purpose.is_standard() {
            "Current deployment"
        } else {
            "Selected earlier deployment"
        },
    );
    let selected_last = journal.as_ref().ok().and_then(|j| j.last_stake.as_ref());
    let panel_state = panel.then(|| panel_journal(app));
    let journal = panel_state.as_ref().unwrap_or(journal);
    let f = &c.staking;
    let family = journal.as_ref().ok();
    let row = family.and_then(|j| j.pending.as_ref()).map(|(_, r)| r);
    let pending = row.filter(|r| r.staking());
    let blocked = row.is_some() || journal.is_err();
    let last = selected_last;
    let verified = c
        .moderator
        .as_ref()
        .filter(|e| !f.refresh && f.error.is_none() && f.accepts(&e.source));
    let confirmed =
        last.is_some_and(|r| r.resolved_hash.is_some() && r.resolved_hash == f.confirmed);
    let withdrawn = confirmed
        && last
            .is_some_and(|r| r.action == "withdraw" && r.resolved_outcome() == Some("confirmed"));
    let watch = pending.and_then(|r| f.watch(r));
    let (mut title, mut next) = verified.map(|e| task(e, p, withdrawn)).unwrap_or_else(|| {
        if f.refresh || f.reading || app.busy {
            ("Checking stake…".into(), String::new())
        } else {
            (
                "Stake not verified".into(),
                f.error
                    .map(problem)
                    .unwrap_or_else(|| "Refresh to check current registry membership.".into()),
            )
        }
    });
    let earlier = family
        .and_then(|j| j.pending.as_ref())
        .filter(|(origin, r)| {
            r.staking()
                && !origin
                    .deployment
                    .stakes
                    .address
                    .eq_ignore_ascii_case(&p.deployment.stakes.address)
        });
    let receipt = if let Some((origin, r)) = earlier {
        let registry = &origin.deployment.stakes.address;
        let message = watch.map(|w| w.message.clone()).unwrap_or_else(|| {
            if r.hash.is_some() {
                "Checking the saved transaction…".into()
            } else {
                "Outcome unknown. Enter the wallet hash before retrying.".into()
            }
        });
        next.clear();
        format!("Previous withdrawal pending · Registry {registry}. {message}")
    } else if let Some(r) = pending {
        title = format!("{} pending", name(&r.action));
        if let Some(e) = verified {
            next = if e.moderator.staked {
                let (_, status) = task(e, p, false);
                if e.moderator.frozen_until > e.source.timestamp || e.moderator.open_votes > 0 {
                    format!("Currently staked. {status}")
                } else {
                    "The registry currently shows a stake. The transaction is still unresolved."
                        .into()
                }
            } else if e.funds.balance < e.funds.stake_amount {
                format!(
                    "Not staked. Wallet balance: {}. Staking requires {}.",
                    amount(e.funds.balance, p),
                    amount(e.funds.stake_amount, p)
                )
            } else if e.funds.allowance >= e.funds.stake_amount {
                "The registry shows no stake. Allowance is available. Wait for confirmation before another send.".into()
            } else {
                "The registry shows no stake. Another send stays blocked until this request is resolved.".into()
            };
        }
        watch.map(|w| w.message.clone()).unwrap_or_else(|| {
            if r.hash.is_some() {
                "Checking the saved transaction…".into()
            } else {
                "Outcome unknown. Check wallet activity for the hash.".into()
            }
        })
    } else if let Some(r) = row {
        requests::summary(r)
    } else if journal.is_err() {
        "Saved requests unavailable. Keep this browser’s data and retry before sending.".into()
    } else if let Some(r) = last {
        if confirmed {
            result(r)
        } else {
            format!("Saved result: {}", result(r))
        }
    } else {
        String::new()
    };
    let origin = row.filter(|_| earlier.is_none()).or(last).filter(|r| {
        !r.contract
            .eq_ignore_ascii_case(&p.deployment.moderation.address)
    });
    let source = origin
        .map(|r| {
            format!(
                " · Earlier contract {}…{}",
                &r.contract[..8],
                &r.contract[38..]
            )
        })
        .unwrap_or_default();
    text(
        "stake-owner",
        &format!(
            "Chiado · {}…{} · Registry {}…{}{source}",
            &who[..8],
            &who[who.len() - 6..],
            &p.deployment.stakes.address[..8],
            &p.deployment.stakes.address[38..]
        ),
    );
    text("stake-receipt", &receipt);
    let resolved = last.is_some_and(|r| {
        f.watches
            .get(&r.contract)
            .is_some_and(|w| r.same_submission(&w.request) || r.hash.as_ref() == Some(&w.candidate))
    });
    text(
        "stake-warning",
        if resolved {
            ""
        } else {
            f.warning.as_deref().unwrap_or("")
        },
    );
    text(
        "stake-checked",
        &if f.reading {
            "Checking stake, balance and allowance…".into()
        } else if let Some(e) = verified {
            format!(
                "Verified at Chiado block {} · {}",
                e.source.number,
                moment(e.source.timestamp)
            )
        } else {
            String::new()
        },
    );
    text("stake-state", &title);
    text("stake-next", &next);
    let active = verified
        .is_some_and(|e| e.moderator.staked && e.moderator.frozen_until <= e.source.timestamp);
    let _ = element("stake-section").set_attribute(
        "data-active",
        if active && !blocked { "true" } else { "false" },
    );
    journey::hidden("stake-blocker", row.is_none_or(Request::staking));
    disabled("stake-blocker", app.busy || c.pending.is_some());
    journey::hidden("stake-recovery", pending.is_none());
    text(
        "refresh-stake",
        if journal.is_err() {
            if c.reloading_journal {
                "Checking saved requests…"
            } else {
                "Retry saved requests"
            }
        } else if pending.is_some() {
            "Check transaction"
        } else {
            "Refresh stake"
        },
    );
    render_details(
        app,
        p,
        who,
        verified,
        blocked,
        withdrawn,
        if earlier.is_some() {
            last
        } else {
            pending.or(last)
        },
        watch.filter(|_| earlier.is_none()),
    );
    let needs_setup =
        verified.is_some_and(|e| !e.moderator.staked && !withdrawn && p.purpose.is_standard());
    journey::hidden(
        "home-stake",
        panel
            || pending.is_none()
                && !needs_setup
                && f.error.is_none()
                && (resolved || f.warning.is_none()),
    );
    let previous = f
        .earlier
        .iter()
        .any(|r| matches!(&r.evidence,Some(Ok(e)) if e.moderator.staked));
    if previous && needs_setup && row.is_none() && journal.is_ok() {
        title = "Previous stake found".into();
        next = "Your earlier deposit is separate. You are not staked on the current deployment."
            .into();
    }
    text("home-stake-title", &title);
    text(
        "home-stake-note",
        if pending.is_some() { &receipt } else { &next },
    );
    text(
        "home-stake-open",
        if pending.is_some() {
            "Check stake"
        } else if previous {
            "View stakes"
        } else if needs_setup {
            "Continue staking"
        } else {
            "Stake details"
        },
    );
}

fn render_details(
    app: &App,
    p: &ModeratorProfile,
    who: &str,
    verified: Option<&ModeratorEvidence>,
    blocked: bool,
    withdrawn: bool,
    record: Option<&Request>,
    watch: Option<&Watch>,
) {
    let c = &app.controls;
    let panel = c.journey.support == Some(journey::Support::Stake);
    let mut details = format!(
        "Account: {who}\nStake registry: {}\nCase contract: {}",
        p.deployment.stakes.address, p.deployment.moderation.address
    );
    let mut enabled = None;
    if let Some(e) = verified {
        let funds = &e.funds;
        let exact = |v| crate::browser::token_amounts::describe(v, p.display.as_ref());
        details.push_str(&format!(
            "\nChecked at block {}\nRequired: {}\nBalance: {}\nAllowance: {}\nOpen votes: {}",
            e.source.number,
            exact(funds.stake_amount),
            exact(funds.balance),
            exact(funds.allowance),
            e.moderator.open_votes
        ));
        let actions = staking_actions(
            &e.moderator,
            e.source.timestamp,
            funds.stake_amount,
            funds.balance,
            funds.allowance,
        );
        if !blocked {
            if actions.withdraw && c.journey.maintenance {
                enabled = Some("withdraw-stake");
            } else if p.purpose.is_standard() && actions.approve_stake {
                enabled = Some("approve-stake");
            } else if p.purpose.is_standard() && actions.stake {
                enabled = Some("stake");
            }
        }
        let required = amount(funds.stake_amount, p);
        text("approve-stake", &format!("Approve {required}"));
        text("stake", &format!("Stake {required}"));
        text("withdraw-stake", &format!("Withdraw {required}"));
    }
    if let Some(r) = record {
        if let Some(hash) = &r.hash {
            details.push_str(&format!("\nOriginal transaction: {hash}"));
        }
        if let Some(hash) = watch
            .map(|w| &w.candidate)
            .or(r.resolved_hash.as_ref())
            .filter(|h| Some(*h) != r.hash.as_ref())
        {
            details.push_str(&format!("\nFollow-up transaction: {hash}"));
        }
    }
    text("stake-status", &details);
    for id in ["approve-stake", "stake", "withdraw-stake"] {
        journey::hidden(id, enabled != Some(id));
        disabled(
            id,
            enabled != Some(id) || c.staking.reading || app.busy || c.pending.is_some(),
        );
    }
    let optional = verified.is_some_and(|e| {
        !e.moderator.staked && (withdrawn || e.funds.balance < e.funds.stake_amount)
    });

    let optional_area = element("stake-optional");
    if optional != optional_area.has_attribute("data-secondary") {
        if optional {
            let _ = optional_area.set_attribute("data-secondary", "");
            let _ = optional_area.remove_attribute("open");
        } else {
            let _ = optional_area.remove_attribute("data-secondary");
            let _ = optional_area.set_attribute("open", "");
        }
    }
    journey::hidden("stake-optional-label", !optional);
    journey::hidden(
        "stake-optional",
        enabled.is_none() || enabled == Some("withdraw-stake"),
    );
    text(
        "stake-optional-label",
        if withdrawn {
            "Stake again"
        } else {
            "Approval options"
        },
    );
    text(
        "stake-details-label",
        if enabled == Some("withdraw-stake") {
            "Withdraw stake & view details"
        } else {
            "Balance, allowance and registry"
        },
    );
    text(
        "close-task-support",
        match if blocked {
            Return::Close
        } else {
            destination(app)
        } {
            Return::Browse => "Browse available cases",
            Return::Retry => "Check case eligibility",
            Return::Review => "Continue reviewing",
            Return::Resume => "Continue to vote",
            Return::Close if panel && c.journey.view == journey::View::Case => "Return to case",
            _ => "Return to task",
        },
    );
}
