/// Events from the wallet are invalidation signals. A duplicate account event
/// must not turn an already connected account into a reconnect loop.
#[derive(Default, Debug)]
pub struct WalletState {
    pub account: Option<String>,
    pub chain: Option<u64>,
    pub connected: bool,
    pub reconnect: bool,
    pub epoch: u64,
}

impl WalletState {
    pub fn account_changed(&mut self, account: Option<String>) -> bool {
        let normalized = account.map(|a| a.to_lowercase());
        if normalized == self.account {
            return false;
        }
        self.account = normalized;
        self.invalidate();
        true
    }

    pub fn chain_changed(&mut self, chain: Option<u64>) -> bool {
        if chain == self.chain {
            return false;
        }
        self.chain = chain;
        self.invalidate();
        true
    }

    pub fn invalidate(&mut self) {
        self.reconnect |= self.connected;
        self.connected = false;
        self.epoch = self.epoch.wrapping_add(1);
    }
}
