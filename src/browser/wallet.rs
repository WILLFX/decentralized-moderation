//! Explicit EIP-1193 calls. Only the transaction workflow may call send_prepared.
use crate::browser::{transport::quantity, BrowserResult as Result};
use js_sys::{Array, Function, Promise, Reflect};
use serde_json::{json, Value};
use std::rc::Rc;
use wasm_bindgen::{closure::Closure, JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;

#[path = "wallet/discovery.rs"]
mod discovery;
pub(crate) use discovery::{discover, picker_choice, render_picker, select, selected_id};
pub(crate) fn provider() -> Result<JsValue> {
    discovery::provider()
}

#[derive(Default)]
pub(crate) struct Subscriptions {
    bound: bool,
    listeners: Vec<Listener>,
}

struct Listener {
    provider: JsValue,
    remove: Function,
    event: &'static str,
    handler: Closure<dyn FnMut(JsValue)>,
}

impl Listener {
    fn remove(&self) -> bool {
        self.remove
            .call2(
                &self.provider,
                &self.event.into(),
                self.handler.as_ref().unchecked_ref(),
            )
            .is_ok()
    }
}

impl Subscriptions {
    /// Call outside an App borrow: providers may invoke callbacks during removal.
    /// Failed removals retain their closures so JavaScript can still call them.
    pub(crate) fn clear(&mut self) -> Result<()> {
        self.bound = false;
        self.listeners = std::mem::take(&mut self.listeners)
            .into_iter()
            .filter(|listener| !listener.remove())
            .collect();
        if self.listeners.is_empty() {
            Ok(())
        } else {
            Err("WALLET_EVENT_CLEANUP_FAILED")
        }
    }

    /// The caller owns event policy and must permit synchronous provider callbacks.
    pub(crate) fn install(
        &mut self,
        on_event: impl Fn(&'static str, JsValue) + 'static,
    ) -> Result<()> {
        if self.bound {
            return Ok(());
        }
        self.clear()?;
        let provider = provider()?;
        let on = Reflect::get(&provider, &"on".into())
            .and_then(|value| value.dyn_into::<Function>())
            .map_err(|_| "WALLET_EVENTS_UNAVAILABLE")?;
        // Validate cleanup support before registering any callback.
        let remove = Reflect::get(&provider, &"removeListener".into())
            .and_then(|value| value.dyn_into::<Function>())
            .map_err(|_| "WALLET_EVENTS_UNAVAILABLE")?;
        let on_event = Rc::new(on_event);
        let listeners: Vec<Listener> = ["accountsChanged", "chainChanged", "disconnect"]
            .into_iter()
            .map(|event| {
                let on_event = on_event.clone();
                Listener {
                    provider: provider.clone(),
                    remove: remove.clone(),
                    event,
                    handler: Closure::<dyn FnMut(JsValue)>::new(move |value| {
                        on_event(event, value)
                    }),
                }
            })
            .collect();
        match crate::browser::registration::install_handlers(
            listeners,
            |listener| {
                on.call2(
                    &listener.provider,
                    &listener.event.into(),
                    listener.handler.as_ref().unchecked_ref(),
                )
                .is_ok()
            },
            Listener::remove,
        ) {
            Ok(listeners) => {
                self.listeners = listeners;
                self.bound = true;
                Ok(())
            }
            Err(retained) => {
                self.listeners = retained;
                Err("WALLET_EVENT_REGISTRATION_FAILED")
            }
        }
    }
}

async fn request(method: &str, params: Value) -> Result<JsValue> {
    let p = provider()?;
    let f = Reflect::get(&p, &"request".into())
        .map_err(|_| "WALLET_UNAVAILABLE")?
        .dyn_into::<Function>()
        .map_err(|_| "WALLET_UNAVAILABLE")?;
    let envelope = js_sys::JSON::parse(&json!({"method":method,"params":params}).to_string())
        .map_err(|_| "INVALID_WALLET_REQUEST")?;
    let promise = f
        .call1(&p, &envelope)
        .map_err(wallet_error)?
        .dyn_into::<Promise>()
        .map_err(|_| "WALLET_REQUEST_FAILED")?;
    JsFuture::from(promise).await.map_err(wallet_error)
}
fn wallet_error(error: JsValue) -> &'static str {
    if Reflect::get(&error, &"code".into())
        .ok()
        .and_then(|v| v.as_f64())
        == Some(4001.0)
    {
        "WALLET_REJECTED"
    } else {
        "WALLET_REQUEST_FAILED"
    }
}
pub(crate) async fn read(method: &str) -> Result<JsValue> {
    if !["eth_requestAccounts", "eth_accounts", "eth_chainId"].contains(&method) {
        return Err("READ_METHOD_REQUIRED");
    }
    request(method, json!([])).await
}
pub(crate) fn account(value: &JsValue) -> Result<String> {
    if !Array::is_array(value) {
        return Err("INVALID_WALLET_ACCOUNTS");
    }
    let first = Array::from(value)
        .get(0)
        .as_string()
        .ok_or("NO_WALLET_ACCOUNT")?;
    check_hex(&first, 20, true)?;
    Ok(first.to_ascii_lowercase())
}
fn check_hex(value: &str, bytes: usize, nonzero: bool) -> Result<()> {
    if value.len() != 2 + bytes * 2
        || !value.starts_with("0x")
        || !value[2..].bytes().all(|v| v.is_ascii_hexdigit())
        || nonzero && value[2..].bytes().all(|v| v == b'0')
    {
        return Err("INVALID_WALLET_VALUE");
    }
    Ok(())
}
#[cfg(feature = "isolated-moderator")]
mod isolated {
    use wasm_bindgen::prelude::*;
    #[wasm_bindgen]
    extern "C" {
        #[wasm_bindgen(catch, js_namespace = moderatorJournal, js_name = checkWallet)]
        pub async fn check(voter: &str) -> Result<JsValue, JsValue>;
        #[wasm_bindgen(catch, js_namespace = moderatorJournal, js_name = submit)]
        pub async fn submit(tx: &str, until: f64) -> Result<JsValue, JsValue>;
    }
}
#[cfg(feature = "isolated-moderator")]
pub(crate) async fn check(chain: u64, voter: &str) -> Result<()> {
    if chain != 10200 || isolated::check(voter).await.ok().and_then(|v| v.as_bool()) != Some(true) {
        return Err("WALLET_CONTEXT_CHANGED");
    }
    Ok(())
}
#[cfg(not(feature = "isolated-moderator"))]
pub(crate) async fn check(chain: u64, voter: &str) -> Result<()> {
    let c = read("eth_chainId")
        .await?
        .as_string()
        .ok_or("INVALID_WALLET_CHAIN")?;
    if quantity(&c)? != chain {
        return Err("WALLET_CHAIN_CHANGED");
    }
    if !account(&read("eth_accounts").await?)?.eq_ignore_ascii_case(voter) {
        return Err("WALLET_ACCOUNT_CHANGED");
    }
    Ok(())
}
/// Caller must check wallet, fresh evidence and its context generation immediately
/// before this call. No extra asynchronous read may delay the final reveal guard.
pub(crate) async fn send_prepared(chain: u64, from: &str, to: &str, data: &str) -> Result<String> {
    if cfg!(feature = "isolated-publisher") && chain != 10200 {
        return Err("WALLET_CHAIN_CHANGED");
    }
    send(chain, from, to, data, None).await
}
/// Moderator write-ahead recovery binds this nonce to the actual wallet request.
/// No asynchronous reads may be added here after the final reveal guard.
pub(crate) async fn send_journaled(
    chain: u64,
    from: &str,
    to: &str,
    data: &str,
    nonce: u64,
    #[cfg(feature = "isolated-moderator")] until: f64,
) -> Result<String> {
    #[cfg(feature = "isolated-moderator")]
    {
        if chain != 10200 {
            return Err("WALLET_CHAIN_CHANGED");
        }
        let tx = transaction(chain, from, to, data, Some(nonce))?;
        let result = isolated::submit(&tx.to_string(), until)
            .await
            .map_err(wallet_error)?;
        if result.as_bool() == Some(false) {
            return Err("WALLET_NOT_DISPATCHED");
        }
        let hash = result.as_string().ok_or("INVALID_TRANSACTION_HASH")?;
        check_hex(&hash, 32, true)?;
        return Ok(hash.to_ascii_lowercase());
    }
    #[cfg(not(feature = "isolated-moderator"))]
    send(chain, from, to, data, Some(nonce)).await
}
fn transaction(chain: u64, from: &str, to: &str, data: &str, nonce: Option<u64>) -> Result<Value> {
    check_hex(from, 20, true)?;
    check_hex(to, 20, true)?;
    if data.len() < 10
        || data.len() % 2 != 0
        || !data.starts_with("0x")
        || !data[2..].bytes().all(|v| v.is_ascii_hexdigit())
    {
        return Err("INVALID_TRANSACTION");
    }
    let mut tx =
        json!({"chainId":format!("0x{chain:x}"),"from":from,"to":to,"data":data,"value":"0x0"});
    if let Some(nonce) = nonce {
        tx["nonce"] = json!(format!("0x{nonce:x}"));
    }
    Ok(tx)
}
async fn send(chain: u64, from: &str, to: &str, data: &str, nonce: Option<u64>) -> Result<String> {
    let tx = transaction(chain, from, to, data, nonce)?;
    let result = request("eth_sendTransaction", json!([tx])).await?;
    #[cfg(feature = "isolated-publisher")]
    if result.as_bool() == Some(false) {
        return Err("WALLET_NOT_DISPATCHED");
    }
    let hash = result.as_string().ok_or("INVALID_TRANSACTION_HASH")?;
    check_hex(&hash, 32, true)?;
    Ok(hash.to_ascii_lowercase())
}
