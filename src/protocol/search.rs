//! Read-only registry discovery and authenticated approval bindings.
use crate::{
    keccak256_hex,
    moderator::{CaseInfo, Uint256},
    CoreError, ModeratorProfile,
};
use std::collections::BTreeSet;
type Result<T> = std::result::Result<T, CoreError>;
#[derive(Clone)]
pub struct SearchProfile {
    pub access: ModeratorProfile,
    pub content_gateway: String,
    pub page_size: usize,
}
pub fn normalize_topic(input: &str) -> Result<(String, String)> {
    if input.encode_utf16().count() > 4096 {
        return Err(CoreError("INVALID_TOPIC"));
    }
    let normalized = crate::review::normalize_topic_text(input);
    if !(1..=64).contains(&normalized.chars().count()) {
        return Err(CoreError("INVALID_TOPIC"));
    }
    let key = keccak256_hex(normalized.as_bytes());
    Ok((normalized, key))
}
pub fn pair_hash(a: &str, b: &str) -> Result<String> {
    let a = Uint256::hex(a)?;
    let b = Uint256::hex(b)?;
    Ok(keccak256_hex(&[a.0.as_slice(), b.0.as_slice()].concat()))
}
pub fn increment(mut id: Uint256) -> Result<Uint256> {
    for b in id.0.iter_mut().rev() {
        let (n, carry) = b.overflowing_add(1);
        *b = n;
        if !carry {
            return Ok(id);
        }
    }
    Err(CoreError("INTEGER_OVERFLOW"))
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Binding {
    pub origin: Option<crate::versioning::Origin>,
    pub case_id: Uint256,
    pub claim: String,
    pub content: String,
    pub metadata: String,
    pub topics: Vec<String>,
}
pub fn candidate(id: Uint256, c: &CaseInfo, topics: Vec<String>) -> Result<Option<Binding>> {
    if c.action_type > 1 || !(1..=5).contains(&c.topic_count) {
        return Err(CoreError("INVALID_CONTRACT_STATE"));
    }
    if c.action_type != 0 {
        return Ok(None);
    }
    if topics.len() != 5
        || topics[c.topic_count as usize..]
            .iter()
            .any(|t| Uint256::hex(t) != Ok(Uint256::ZERO))
        || topics[..c.topic_count as usize]
            .iter()
            .any(|t| Uint256::hex(t) == Ok(Uint256::ZERO))
        || pair_hash(&c.content_hash, &c.meta_hash)? != c.claim_key
    {
        return Err(CoreError("INVALID_CONTRACT_STATE"));
    }
    if c.phase != 5 || c.preliminary != 1 {
        return Ok(None);
    }
    Ok(Some(Binding {
        origin: None,
        case_id: id,
        claim: c.claim_key.clone(),
        content: c.content_hash.clone(),
        metadata: c.meta_hash.clone(),
        topics: topics[..c.topic_count as usize].to_vec(),
    }))
}
pub fn decode_page(raw: &str, maximum: usize) -> Result<Vec<String>> {
    let bytes = hex::decode(
        raw.strip_prefix("0x")
            .ok_or(CoreError("INVALID_ABI_RESULT"))?,
    )
    .map_err(|_| CoreError("INVALID_ABI_RESULT"))?;
    if bytes.len() < 64 || bytes.len() > 64 + maximum * 32 {
        return Err(CoreError("INVALID_ABI_RESULT"));
    }
    let word =
        |i| -> Result<u64> { crate::decode_uint(&format!("0x{}", hex::encode(&bytes[i..i + 32]))) };
    if word(0)? != 32 {
        return Err(CoreError("INVALID_ABI_RESULT"));
    }
    let n = word(32)? as usize;
    if n > maximum || bytes.len() != 64 + n * 32 {
        return Err(CoreError("INVALID_ABI_RESULT"));
    }
    let out = bytes[64..]
        .chunks_exact(32)
        .map(|w| format!("0x{}", hex::encode(w)))
        .collect::<Vec<_>>();
    if out.iter().any(|k| Uint256::hex(k) == Ok(Uint256::ZERO))
        || out.iter().collect::<BTreeSet<_>>().len() != out.len()
    {
        return Err(CoreError("INVALID_REGISTRY_PAGE"));
    }
    Ok(out)
}
pub fn verify_entry(raw: &str) -> Result<()> {
    if raw.len() != 450
        || !raw.starts_with("0x")
        || !raw[2..].bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Err(CoreError("INVALID_ABI_RESULT"));
    }
    let w = (0..7)
        .map(|i| Uint256::hex(&format!("0x{}", &raw[2 + i * 64..2 + (i + 1) * 64])))
        .collect::<Result<Vec<_>>>()?;
    let nums = w.iter().map(|x| x.as_u64()).collect::<Result<Vec<_>>>()?;
    if nums[0] != 1
        || ![1, 2].contains(&nums[1])
        || nums[2] > 1
        || nums[3] > 1
        || nums[4] > u32::MAX as u64
        || nums[5] > u32::MAX as u64
        || nums[6] >= (1 << 40)
    {
        return Err(CoreError("INVALID_REGISTRY_ENTRY"));
    }
    Ok(())
}
