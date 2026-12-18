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
    element("app").set_inner_html(include_str!("view.html"));
    let app = Rc::new(RefCell::new(App::default()));
    let discovery_app = app.clone();
    let _ = crate::browser::wallet::discover(Rc::new(move || {
        controls::render(&discovery_app.borrow())
    }));
    controls::mount(app.clone());
    bind_official_version(app.clone());
    controls::install_journey(app.clone());
    bind_wallet_picker(app.clone());
    bind_connect(app.clone());
    {
        let profile = crate::browser::official::current().map_err(JsValue::from_str)?;
        crate::browser::versions::populate(&profile.deployment);
        app.borrow_mut().profile = Some(profile);

        text("notice-source", "");
        controls::render(&app.borrow());
        controls::start_home(&app);
        controls::restore_route(&app);
    }

    // Discovery never requests accounts. Subscribe to a chosen provider only
    // when the person explicitly connects it.
    Ok(())
}

fn update_wallet(app: &App) {
    let status = if app.wallet.connected {
        "Connected"
    } else {
        "Not connected"
    };
    text(
        "wallet",
        &format!(
            "{status}\nAccount: {}\nWallet chain: {}",
            app.wallet.account.as_deref().unwrap_or("not selected"),
            app.wallet
                .chain
                .map(|v| v.to_string())
                .unwrap_or_else(|| "not checked".into())
        ),
    );
    text(
        "connect",
        if app.wallet.connected {
            "Refresh wallet connection"
        } else {
            "Connect wallet"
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
            state.vault.lock();
            state.controls.clear_context();
            state.controls.journey_cancelled();
            state.profile = Some(selected.clone());
        }
        controls::clear_dom();
        crate::browser::versions::populate(&selected.deployment);
        controls::source_changed(&app);
        // A case number is scoped to its contract, not portable across versions.
        element("case-id")
            .unchecked_into::<web_sys::HtmlInputElement>()
            .set_value("");

        update_wallet(&app.borrow());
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
        s.wallet.chain = None;
        s.vault.lock();
        s.controls.clear_context();
        s.controls.journey_cancelled();
    }
    controls::clear_dom();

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
            app.borrow_mut().wallet.invalidate();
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
                if chain != profile.deployment.chain_id {
                    return Err("WALLET_CHAIN_MISMATCH: select the configured network in wallet.");
                }
                let current = account(&wallet_request("eth_accounts").await?)?;
                if selected != current || epoch != app.borrow().wallet.epoch {
                    return Err("WALLET_CONTEXT_CHANGED: reconnect the selected account.");
                }
                let mut s = app.borrow_mut();
                if s.wallet.account.as_deref() != Some(current.as_str())
                    || s.wallet.chain != Some(chain)
                {
                    s.wallet.invalidate();
                    s.vault.lock();
                    s.controls.clear_context();
                    if !s.busy {
                        s.controls.journey_cancelled();
                    }
                    controls::clear_dom();
                }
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
                        s.vault.lock();
                        s.controls.clear_context();
                        if !s.busy {
                            s.controls.journey_cancelled();
                        }
                    }
                    controls::clear_dom();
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
                    s.wallet.invalidate();
                    true
                }
            }
        };
        if changed {
            {
                let mut s = app.borrow_mut();
                s.vault.lock();
                s.controls.clear_context();
                if !s.busy {
                    s.controls.journey_cancelled();
                }
            }
            controls::clear_dom();
            update_wallet(&app.borrow());

            notice("Wallet context changed. Reconnect the intended account before checking again.");
        }
    });
    app.borrow_mut().wallet_subscriptions = subscriptions;
    result.map_err(wallet_event_error)
}
