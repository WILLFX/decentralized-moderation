//! Pinned read-only search transport. Each call checks cancellation before and after IO.
use crate::browser::{
    transport::{as_str, parse_block, quantity, rpc},
    BrowserResult as Result,
};
use serde_json::{json, Value};
use std::{
    cell::{Cell, RefCell},
    collections::BTreeSet,
    rc::Rc,
};
use swarm_core::moderator::SourceBlock;
use swarm_core::{
    link_checks, selector, verify_guidelines, verify_link, verify_runtime, ModeratorProfile,
};
#[derive(Clone)]
pub(super) struct Context {
    pub source: SourceBlock,
    pub pin: Value,
    pub calls: Cell<usize>,
    versions: Rc<RefCell<BTreeSet<String>>>,
}
#[derive(Clone)]
pub(super) struct Reader {
    pub profile: ModeratorProfile,
    pub generation: Rc<Cell<u64>>,
    pub expected: u64,
}
impl Reader {
    pub fn live(&self) -> Result<()> {
        if self.generation.get() != self.expected {
            Err("CANCELLED")
        } else {
            Ok(())
        }
    }
    pub async fn rpc(&self, method: &str, args: Value) -> Result<Value> {
        // Retry only idempotent transport reads. An RPC error, invalid result
        // or changed source must go through the ordinary verification path.
        for delay in [400, 1200] {
            self.live()?;
            let result = rpc(&self.profile, method, args.clone()).await;
            self.live()?;
            if !matches!(result, Err(code) if transient(code)) {
                return result;
            }
            wait(delay).await?;
        }
        self.live()?;
        let result = rpc(&self.profile, method, args).await;
        self.live()?;
        result
    }
    pub async fn call(&self, c: &Context, to: &str, sig: &str, args: &str) -> Result<String> {
        c.calls.set(c.calls.get().saturating_add(1));
        Ok(as_str(
            &self
                .rpc(
                    "eth_call",
                    json!([{"to":to,"data":format!("{}{}",selector(sig),args)},c.pin]),
                )
                .await?,
        )?
        .into())
    }
    pub async fn index(&self, c: &Context, sig: &str, args: &str) -> Result<String> {
        self.call(c, &self.profile.deployment.index.address, sig, args)
            .await
    }
    pub async fn begin(&self, anchor: Option<&Context>) -> Result<Context> {
        self.chain().await?;
        let tag = anchor
            .map(|c| format!("0x{:x}", c.source.number))
            .unwrap_or("latest".into());
        let source = parse_block(
            &self
                .rpc("eth_getBlockByNumber", json!([tag, false]))
                .await?,
        )?;
        if anchor.is_some_and(|a| a.source != source) {
            return Err("SOURCE_BLOCK_CHANGED");
        }
        let c = Context {
            pin: json!({"blockHash":source.hash,"requireCanonical":true}),
            source,
            versions: Default::default(),
            calls: Cell::new(0),
        };
        crate::browser::versioning::verify_deployment(
            &self.profile.deployment,
            &c.pin,
            |method, args| self.rpc(method, args),
            Some(131074),
            |error, _| error,
        )
        .await?;
        Ok(c)
    }
    pub async fn version_at(&self, c: &Context, address: &str) -> Result<ModeratorProfile> {
        self.live()?;
        let p = swarm_core::versioning::select(&self.profile, address).map_err(|e| e.0)?;
        // A fresh begin() always verifies again. Only immutable deployment
        // evidence at this block is shared, never a claim or its membership.
        if c.versions.borrow().contains(address) {
            return Ok(p);
        }
        let d = &p.deployment;
        let code = self
            .rpc("eth_getCode", json!([d.moderation.address, c.pin]))
            .await?;
        verify_runtime(&d.moderation, as_str(&code)?).map_err(|e| e.0)?;
        for link in link_checks(d)
            .into_iter()
            .filter(|l| l.contract_address.eq_ignore_ascii_case(address))
        {
            verify_link(
                &link,
                &self
                    .call(c, &link.contract_address, link.signature, "")
                    .await?,
            )
            .map_err(|e| e.0)?;
        }
        for check in swarm_core::versioning::word_checks(d).map_err(|e| e.0)? {
            swarm_core::versioning::verify_word(
                &check,
                &self
                    .call(c, &check.contract, check.signature, &check.args)
                    .await?,
            )
            .map_err(|e| e.0)?;
        }
        verify_guidelines(
            d,
            &self.call(c, address, "guidelinesVersion()", "").await?,
            &self.call(c, address, "guidelinesHash()", "").await?,
        )
        .map_err(|e| e.0)?;
        c.versions.borrow_mut().insert(address.to_owned());
        Ok(p)
    }
    pub async fn finish(&self, c: &Context) -> Result<()> {
        let b = parse_block(
            &self
                .rpc(
                    "eth_getBlockByNumber",
                    json!([format!("0x{:x}", c.source.number), false]),
                )
                .await?,
        )?;
        if b != c.source {
            return Err("SOURCE_BLOCK_CHANGED");
        }
        self.chain().await
    }
    async fn chain(&self) -> Result<()> {
        if quantity(as_str(&self.rpc("eth_chainId", json!([])).await?)?)?
            != self.profile.deployment.chain_id
        {
            Err("SOURCE_CHAIN_CHANGED")
        } else {
            Ok(())
        }
    }
}

pub(super) fn transient(code: &str) -> bool {
    matches!(code, "RESOURCE_UNAVAILABLE" | "RESOURCE_READ_FAILED")
}

pub(super) async fn wait(ms: i32) -> Result<()> {
    let pause = js_sys::Promise::new(&mut |resolve, reject| {
        if web_sys::window()
            .and_then(|w| {
                w.set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, ms)
                    .ok()
            })
            .is_none()
        {
            let _ = reject.call0(&wasm_bindgen::JsValue::UNDEFINED);
        }
    });
    wasm_bindgen_futures::JsFuture::from(pause)
        .await
        .map(|_| ())
        .map_err(|_| "READ_FAILED")
}
