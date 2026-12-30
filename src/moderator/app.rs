use super::state::WalletState;
use crate::browser::transport::quantity;
use std::{cell::RefCell, rc::Rc};
use swarm_core::ModeratorProfile;
use wasm_bindgen::{closure::Closure, prelude::*, JsCast};
use wasm_bindgen_futures::spawn_local;
use web_sys::Element;

use crate::browser::wallet::{account, read as wallet_request, Subscriptions};
#[path = "controls.rs"]
mod controls;
type Result<T> = std::result::Result<T, &'static str>;

#[derive(Default)]
struct App {
    profile: Option<ModeratorProfile>,
    wallet: WalletState,
    busy: bool,
    wallet_subscriptions: Subscriptions,
    vault: crate::moderator::vault::VoteVault,
    controls: controls::State,
}

impl App {
    // Wallet events invalidate access. Only the verified connect paths below
    // may attach another account's journal and review positions.
    fn clear_participation(&mut self) {
        self.vault.lock();
        self.controls.disconnect_reviews();
        self.controls.journey_cancelled();
        controls::clear_wallet_view();
    }

    fn wallet_status(&self) -> String {
        if self.wallet.connected {
            return format!("Connected · Chiado (10200) · {}", self.wallet.account.as_deref().unwrap_or("Account unavailable"));
        }
        if let Some(chain) = self.wallet.chain.filter(|n| *n != 10200) {
            return format!("Disconnected · Wallet network {chain}. Select Chiado (10200) and reconnect.");
        }
        "Disconnected · Chiado testnet (10200) required for participation.".into()
    }
}

fn document() -> web_sys::Document {
    web_sys::window().unwrap().document().unwrap()
}
fn element(id: &str) -> Element {
    document().get_element_by_id(id).unwrap()
}
fn text(id: &str, value: &str) {
    element(id).set_text_content(Some(value));
}
fn notice(value: &str) {
    text("notice", value);
    controls::show_notice(value);
}

pub fn start() -> std::result::Result<(), JsValue> {
    crate::browser::application_origin().map_err(JsValue::from_str)?;
    mount().map(|_| ())
}

#[cfg(feature = "isolated-moderator")]
#[wasm_bindgen]
pub fn start_isolated(
    event: web_sys::MessageEvent,
    envelope: Option<String>,
    guidelines: Vec<u8>,
    save: js_sys::Function,
    subscribe: js_sys::Function,
) -> std::result::Result<JsValue, JsValue> {
    crate::browser::isolated::verify(&event, "weeb3:moderator:read-v1", &guidelines)?;
    if let Some(raw) = &envelope {
        swarm_core::recovery::Envelope::parse(raw).map_err(|e| JsValue::from_str(e.0))?;
    }
    super::vault::install_isolated(envelope, save)?;
    super::evidence::ISOLATED_GUIDELINES
        .with(|g| g.set(guidelines))
        .map_err(|_| JsValue::from_str("ALREADY_STARTED"))?;
    let app = mount()?;
    let updates = app.clone();
    let refresh = Closure::<dyn Fn()>::new(move || {
        controls::journal_changed(&updates);
    });
    subscribe.call1(&JsValue::UNDEFINED, &refresh.into_js_value())?;
    // The authenticated frame owns this callback. No provider enters the app.
    let change = Closure::<dyn FnMut(JsValue, JsValue) -> bool>::new(
        move |address: JsValue, chain: JsValue| {
            let verified = address.as_string().and_then(|value| {
                let voter = account(&js_sys::Array::of1(&value.into())).ok()?;
                let chain = quantity(&chain.as_string()?).ok()?;
                let a = app.borrow();
                (chain == 10200 && a.profile.as_ref()?.deployment.chain_id == chain && !a.busy)
                    .then_some((voter, chain))
            });
            {
                let mut a = app.borrow_mut();
                a.wallet.invalidate();
                a.wallet.account = None;
                a.wallet.chain = None;
                a.clear_participation();
                if let Some((voter, chain)) = &verified {
                    a.wallet.account = Some(voter.clone());
                    a.wallet.chain = Some(*chain);
                    a.wallet.connected = true;
                    a.controls.attach_reviews(voter, *chain);
                }
            }

            update_wallet(&app.borrow());
            if verified.is_some() {
                controls::connected(&app);
            } else {
                controls::resume_public_browse(&app);
            }
            verified.is_some()
        },
    );
    Ok(change.into_js_value())
}

fn mount() -> std::result::Result<Rc<RefCell<App>>, JsValue> {
    element("app").set_inner_html(include_str!("view.html"));
    let app = Rc::new(RefCell::new(App::default()));
    #[cfg(not(feature = "isolated-moderator"))]
    {
        let discovery_app = app.clone();
        let _ = crate::browser::wallet::discover(Rc::new(move || {
            controls::render(&discovery_app.borrow())
        }));
    }
    controls::mount(app.clone());
    bind_official_version(app.clone());
    controls::install_journey(app.clone());
    #[cfg(not(feature = "isolated-moderator"))]
    {
        bind_wallet_picker(app.clone());
        bind_connect(app.clone());
    }
    {
        let profile = crate::browser::official::current().map_err(JsValue::from_str)?;
        crate::browser::versions::populate(&profile.deployment);
        app.borrow_mut().profile = Some(profile);

        text("notice-source", "");
        update_wallet(&app.borrow());
        controls::start_home(&app);
        controls::restore_route(&app);
    }

    // Discovery never requests accounts. Subscribe to a chosen provider only
    // when the person explicitly connects it.
    Ok(app)
}

fn update_wallet(app: &App) {
    let mut status = app.wallet_status();
    if let Some(p) = &app.profile {
        status.push_str(&format!("\nCase contract: {}", p.deployment.moderation.address));
    }
    text("wallet", &status);
    let connect = if app.wallet.reconnect { "Reconnect wallet" } else { "Connect wallet" };
    text("home-connect", connect);
    text("source-heading", if app.wallet.connected { "Wallet connection" } else { connect });
    text(
        "connect",
        if cfg!(feature = "isolated-moderator") && app.wallet.connected {
            "Disconnect from Moderator"
        } else if app.wallet.connected {
            "Refresh wallet connection"
        } else {
            connect
        },
    );
    controls::render(app);
}

fn busy(app: &Rc<RefCell<App>>, value: bool) {
    app.borrow_mut().busy = value;
    for id in ["connect", "profile-version"] {
        if value {
            element(id).set_attribute("disabled", "").unwrap();
        } else {
            element(id).remove_attribute("disabled").unwrap();
        }
    }
    controls::set_busy(value);
    controls::render(&app.borrow());
}

fn bind_official_version(app: Rc<RefCell<App>>) {
    let handler = Closure::<dyn FnMut(web_sys::Event)>::new(move |_| {
        let Some(base) = app.borrow().profile.clone() else {
            return;
        };
        if app.borrow().busy || controls::wallet_selection_locked(&app.borrow()) {
            crate::browser::versions::populate(&base.deployment);
            return;
        }
        let selected = match crate::browser::official::select(&crate::browser::versions::choice()) {
            Ok(profile) => profile,
            Err(error) => {
                notice(error);
                return;
            }
        };
        {
            let mut state = app.borrow_mut();
            state.wallet.invalidate();
            state.clear_participation();
            state.profile = Some(selected.clone());
        }

        crate::browser::versions::populate(&selected.deployment);
        controls::source_changed(&app);
        // A case number is scoped to its contract, not portable across versions.
        element("case-id")
            .unchecked_into::<web_sys::HtmlInputElement>()
            .set_value("");

        update_wallet(&app.borrow());
        controls::resume_public_browse(&app);
        notice("Official case version selected. Reconnect to continue this deployment's work. Your saved votes are retained.");
    });
    element("profile-version")
        .add_event_listener_with_callback("change", handler.as_ref().unchecked_ref())
        .unwrap();
    handler.forget();
}

fn clear_wallet_guidance() {
    text("wallet-guidance", "");
    let _ = element("wallet-recovery-route").set_attribute("hidden", "");
}
fn show_wallet_guidance(code: &str) -> bool {
    let Some(message) = crate::moderator::view::wallet_guidance(code) else {
        return false;
    };
    text("wallet-guidance", message);
    if code == "WALLET_SELECTION_REQUIRED" {
        let _ = element("wallet-recovery-route").set_attribute("hidden", "");
    } else {
        let _ = element("wallet-recovery-route").remove_attribute("hidden");
    }
    text("notice-source", "");
    true
}

fn choose_wallet(app: &Rc<RefCell<App>>) -> Result<bool> {
    let id = crate::browser::wallet::picker_choice("wallet-picker")?;
    if crate::browser::wallet::selected_id() == Some(id) {
        return Ok(false);
    }
    {
        let mut s = app.borrow_mut();
        s.wallet.invalidate();
        s.wallet.account = None;
        s.clear_participation();
    }
    controls::resume_public_browse(app);

    cleanup_wallet_events(app)?;
    crate::browser::wallet::select(id)?;
    update_wallet(&app.borrow());
    Ok(true)
}
fn bind_wallet_picker(app: Rc<RefCell<App>>) {
    let handler = Closure::<dyn FnMut(web_sys::Event)>::new(move |_| {
        if controls::wallet_selection_locked(&app.borrow()) {
            controls::render(&app.borrow());
            return;
        }
        clear_wallet_guidance();
        match choose_wallet(&app) {
            Ok(true) => notice("Wallet selected. Connect your intended account."),
            Ok(false) => {}
            Err(code) => {
                if !show_wallet_guidance(code) {
                    notice(code);
                }
            }
        }
        update_wallet(&app.borrow());
    });
    element("wallet-picker")
        .add_event_listener_with_callback("change", handler.as_ref().unchecked_ref())
        .unwrap();
    handler.forget();
}

fn bind_connect(app: Rc<RefCell<App>>) {
    let handler = Closure::<dyn FnMut(web_sys::Event)>::new(move |_| {
        if app.borrow().busy {
            return;
        }
        let Some(profile) = app.borrow().profile.clone() else {
            notice("Official configuration unavailable. Reload the application.");
            return;
        };
        let app = app.clone();
        clear_wallet_guidance();
        let revision = controls::navigation_revision(&app.borrow());
        if let Err(code) = choose_wallet(&app) {
            if !show_wallet_guidance(code) {
                notice(code);
            }
            update_wallet(&app.borrow());
            controls::focus_source(
                &app,
                if code == "WALLET_SELECTION_REQUIRED" {
                    "wallet-picker"
                } else {
                    "wallet-guidance"
                },
            );
            return;
        }
        busy(&app, true);
        // A provider can be injected after the module starts.
        if let Err(code) = bind_wallet_events(&app) {
            {
                let mut a = app.borrow_mut();
                a.wallet.invalidate();
                a.clear_participation();
            }
            controls::resume_public_browse(&app);
            update_wallet(&app.borrow());

            if !show_wallet_guidance(code) {
                notice(code);
            }
            busy(&app, false);
            controls::focus_source(&app, "wallet-guidance");
            return;
        }

        notice("Waiting for wallet account access…");
        spawn_local(async move {
            let result: Result<()> = async {
                let selected = account(&wallet_request("eth_requestAccounts").await?)?;
                // Initial authorization can emit accountsChanged before returning.
                let epoch = app.borrow().wallet.epoch;
                let chain = quantity(
                    &wallet_request("eth_chainId")
                        .await?
                        .as_string()
                        .ok_or("INVALID_WALLET_CHAIN")?,
                )?;
                if epoch != app.borrow().wallet.epoch {
                    return Err("WALLET_CONTEXT_CHANGED: reconnect the selected account.");
                }
                if chain != profile.deployment.chain_id {
                    app.borrow_mut().wallet.chain = Some(chain);
                    return Err("WALLET_CHAIN_MISMATCH: select the configured network in wallet.");
                }
                let current = account(&wallet_request("eth_accounts").await?)?;
                if selected != current || epoch != app.borrow().wallet.epoch {
                    return Err("WALLET_CONTEXT_CHANGED: reconnect the selected account.");
                }
                let mut s = app.borrow_mut();
                if !s.wallet.connected || s.wallet.account.as_deref() != Some(current.as_str())
                    || s.wallet.chain != Some(chain)
                {
                    s.wallet.invalidate();
                    s.clear_participation();
                }
                s.controls.attach_reviews(&current, chain);
                s.wallet.account = Some(current);
                s.wallet.chain = Some(chain);
                s.wallet.connected = true;
                update_wallet(&s);
                Ok(())
            }
            .await;
            let connected = result.is_ok();
            match result {
                Ok(()) => {
                    notice("Wallet connected. Case reads verify the deployment automatically.")
                }
                Err(code) => {
                    {
                        let mut s = app.borrow_mut();
                        s.wallet.invalidate();
                    s.clear_participation();
                }
                controls::resume_public_browse(&app);
                    update_wallet(&app.borrow());
                    if !show_wallet_guidance(code) {
                        notice(code);
                    }
                }
            }
            busy(&app, false);
            if controls::navigation_revision(&app.borrow()) == revision
                && !element("wallet-guidance")
                    .text_content()
                    .unwrap_or_default()
                    .is_empty()
            {
                controls::focus_source(&app, "wallet-guidance");
            } else if connected && controls::navigation_revision(&app.borrow()) == revision {
                controls::connected(&app);
            }
        });
    });
    element("connect")
        .add_event_listener_with_callback("click", handler.as_ref().unchecked_ref())
        .unwrap();
    handler.forget();
}

fn cleanup_wallet_events(app: &Rc<RefCell<App>>) -> Result<()> {
    let mut subscriptions = std::mem::take(&mut app.borrow_mut().wallet_subscriptions);
    let result = subscriptions.clear();
    app.borrow_mut().wallet_subscriptions = subscriptions;
    result.map_err(wallet_event_error)
}

fn wallet_event_error(code: &'static str) -> &'static str {
    match code {
        "WALLET_EVENT_CLEANUP_FAILED" => {
            "WALLET_EVENT_CLEANUP_FAILED: reload this page before connecting."
        }
        "WALLET_EVENT_REGISTRATION_FAILED" => {
            "WALLET_EVENT_REGISTRATION_FAILED: connection was not accepted; retry or reload this page."
        }
        _ => code,
    }
}

fn bind_wallet_events(app: &Rc<RefCell<App>>) -> Result<()> {
    // Provider calls may synchronously invoke the role callback.
    let mut subscriptions = std::mem::take(&mut app.borrow_mut().wallet_subscriptions);
    let weak_app = Rc::downgrade(app);
    let result = subscriptions.install(move |event, value| {
        let Some(app) = weak_app.upgrade() else {
            return;
        };
        let changed = {
            let mut s = app.borrow_mut();
            match event {
                "accountsChanged" => s.wallet.account_changed(account(&value).ok()),
                "chainChanged" => s
                    .wallet
                    .chain_changed(value.as_string().and_then(|v| quantity(&v).ok())),
                    _ => {
                        s.wallet.account = None;
                        s.wallet.chain = None;
                        s.wallet.invalidate();
                        true
                }
            }
        };
        if changed {
            {
                let mut s = app.borrow_mut();
                s.clear_participation();
            }
            update_wallet(&app.borrow());
            controls::resume_public_browse(&app);
            notice("Wallet context changed. Reconnect to check personal work.");
        }
    });
    app.borrow_mut().wallet_subscriptions = subscriptions;
    result.map_err(wallet_event_error)
}
