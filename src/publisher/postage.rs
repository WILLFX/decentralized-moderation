//! Weeb-3 postage operations. Publisher vendors this file unchanged for offline builds.
//! The caller supplies RPC evidence, batch policy and authorization.
use super::U256;

pub const BUCKET_DEPTH: u8 = 16;
const BLOCKS_PER_DAY: u64 = 7200;

pub struct Funding {
    pub initial: U256,
    pub total: U256,
    pub daily: U256,
}

pub fn funding(price: U256, minimum: U256, days: u64, depth: u8) -> Option<Funding> {
    let daily = price.checked_mul(BLOCKS_PER_DAY.into())?;
    let initial = daily.checked_mul(days.into())?.max(minimum);
    let total = total_cost(initial, depth)?;
    Some(Funding {
        initial,
        total,
        daily,
    })
}

pub type Word = [u8; 32];
pub type Call<const N: usize> = (&'static str, [Word; N]);

pub fn total_cost(initial: U256, depth: u8) -> Option<U256> {
    initial.checked_mul(U256::one() << depth)
}

fn word(value: U256) -> Word {
    let mut bytes = [0; 32];
    value.to_big_endian(&mut bytes);
    bytes
}

pub const PRICE: Call<0> = ("lastPrice()", []);
pub const MINIMUM: Call<0> = ("minimumInitialBalancePerChunk()", []);
pub const PAUSED: Call<0> = ("paused()", []);
pub const MIN_BUCKET: Call<0> = ("minimumBucketDepth()", []);
pub const TOKEN: Call<0> = ("bzzToken()", []);
pub const DECIMALS: Call<0> = ("decimals()", []);

pub fn allowance(payer: Word, spender: Word) -> Call<2> {
    ("allowance(address,address)", [payer, spender])
}

pub fn batch_info(batch: Word) -> Call<1> {
    ("batches(bytes32)", [batch])
}

pub fn balance(payer: Word) -> Call<1> {
    ("balanceOf(address)", [payer])
}

pub fn remaining(batch: Word) -> Call<1> {
    ("remainingBalance(bytes32)", [batch])
}

pub fn approve(spender: Word, total: U256) -> Call<2> {
    ("approve(address,uint256)", [spender, word(total)])
}

// Both batches(id) and BatchCreated contain these four consecutive ABI words.
pub fn terms(owner: Word, depth: u8, immutable: bool) -> [Word; 4] {
    [
        owner,
        word(depth.into()),
        word(BUCKET_DEPTH.into()),
        word(u8::from(immutable).into()),
    ]
}

pub fn create(owner: Word, initial: U256, depth: u8, nonce: Word, immutable: bool) -> Call<6> {
    let [owner, depth, bucket, flag] = terms(owner, depth, immutable);
    (
        "createBatch(address,uint256,uint8,uint8,bytes32,bool)",
        [owner, word(initial), depth, bucket, nonce, flag],
    )
}

pub fn top_up(batch: Word, initial: U256) -> Call<2> {
    ("topUp(bytes32,uint256)", [batch, word(initial)])
}
