//! Exact metadata authoring and unsigned listing/removal requests.
use crate::moderator::Uint256;
use crate::review::{normalize_topic_text, parse_metadata, swarm_reference};
use crate::{keccak256_hex, selector, CoreError};
use serde_json::Value;
type Result<T> = std::result::Result<T, CoreError>;
#[derive(Clone, Debug)]
pub struct Draft {
    pub content_hash: String,
    pub meta_hash: String,
    pub topic_keys: Vec<String>,
    pub bytes: Vec<u8>,
    pub changes: Vec<String>,
}
pub fn normalize_reference(value: &str) -> Result<String> {
    let s = value
        .strip_prefix("0x")
        .or_else(|| value.strip_prefix("0X"))
        .unwrap_or(value);
    if s.len() != 64 || !s.bytes().all(|b| b.is_ascii_hexdigit()) || s.bytes().all(|b| b == b'0') {
        return Err(CoreError("INVALID_REFERENCE"));
    }
    Ok(format!("0x{}", s.to_ascii_lowercase()))
}
fn hash(value: &str) -> Result<String> {
    normalize_reference(value)
}
pub fn create_draft(content: &str, metadata: &Value) -> Result<Draft> {
    let content_hash = hash(content)?;
    let object = metadata.as_object().ok_or(CoreError("INVALID_METADATA"))?;
    let order = [
        "schemaVersion",
        "type",
        "title",
        "description",
        "topics",
        "language",
        "contentType",
        "source",
    ];
    if object.keys().any(|k| !order.contains(&k.as_str())) {
        return Err(CoreError("INVALID_METADATA"));
    }
    let input = object
        .get("topics")
        .and_then(Value::as_array)
        .ok_or(CoreError("INVALID_TOPICS"))?;
    if !(1..=5).contains(&input.len()) {
        return Err(CoreError("INVALID_TOPICS"));
    }
    let mut changes = vec![];
    let mut topics = vec![];
    for item in input {
        let original = item.as_str().ok_or(CoreError("INVALID_TOPICS"))?;
        let normalized = normalize_topic_text(original);
        if topics.contains(&normalized) {
            return Err(CoreError("DUPLICATE_TOPICS"));
        }
        if normalized != original {
            changes.push(format!("{} → {}", original, normalized));
        }
        topics.push(normalized);
    }
    let topic_keys = topics
        .iter()
        .map(|t| keccak256_hex(t.as_bytes()))
        .collect::<Vec<_>>();
    let mut fields = vec![];
    for key in order {
        let value = match key {
            "schemaVersion" => {
                if object.get(key).is_some_and(|v| v.as_f64() != Some(1.0)) {
                    return Err(CoreError("INVALID_METADATA_SCHEMA"));
                }
                Some(Value::from(1))
            }
            "topics" => Some(serde_json::json!(topics)),
            _ => object.get(key).cloned(),
        };
        if let Some(v) = value {
            fields.push(format!(
                "{}:{}",
                serde_json::to_string(key).unwrap(),
                serde_json::to_string(&v).map_err(|_| CoreError("INVALID_METADATA"))?
            ));
        }
    }
    let bytes = format!("{{{}}}", fields.join(",")).into_bytes();
    let meta_hash = swarm_reference(&bytes)?;
    parse_metadata(&bytes, &meta_hash, &topic_keys)?;
    Ok(Draft {
        content_hash,
        meta_hash,
        topic_keys,
        bytes,
        changes,
    })
}
pub fn fee(value: &str) -> Result<Uint256> {
    let n = Uint256::decimal(value)?;
    if n.0[..16].iter().any(|b| *b != 0) {
        return Err(CoreError("FEE_OVERFLOW"));
    }
    Ok(n)
}
pub fn encode_approve(moderation: &str, amount: Uint256) -> Result<String> {
    let s = moderation
        .strip_prefix("0x")
        .ok_or(CoreError("INVALID_ADDRESS"))?;
    if s.len() != 40 || !s.bytes().all(|b| b.is_ascii_hexdigit()) || s.bytes().all(|b| b == b'0') {
        return Err(CoreError("INVALID_ADDRESS"));
    }
    fee(&amount.to_decimal())?;
    Ok(format!(
        "{}{:0>64}{}",
        selector("approve(address,uint256)"),
        s,
        amount.abi()
    ))
}
pub fn encode_submit(draft: &Draft, amount: Uint256) -> Result<String> {
    fee(&amount.to_decimal())?;
    parse_metadata(&draft.bytes, &draft.meta_hash, &draft.topic_keys)?;
    encode_submission_parts(
        &draft.content_hash,
        &draft.meta_hash,
        &draft.topic_keys,
        amount,
    )
}
/// Encode an already authenticated public intent, including imported transaction records.
pub fn encode_submission_parts(
    content: &str,
    metadata: &str,
    topics: &[String],
    amount: Uint256,
) -> Result<String> {
    fee(&amount.to_decimal())?;
    if !(1..=5).contains(&topics.len()) {
        return Err(CoreError("INVALID_TOPICS"));
    }
    let mut data = format!(
        "{}{}{}{}{}{}",
        selector("submit(bytes32,bytes32,bytes32[],uint256)"),
        &hash(content)?[2..],
        &hash(metadata)?[2..],
        Uint256::from_u64(128).abi(),
        amount.abi(),
        Uint256::from_u64(topics.len() as u64).abi()
    );
    for (i, key) in topics.iter().enumerate() {
        let key = hash(key)?;
        if topics[..i].iter().any(|k| k.eq_ignore_ascii_case(&key)) {
            return Err(CoreError("DUPLICATE_TOPICS"));
        }
        data.push_str(&key[2..]);
    }
    Ok(data)
}
/// Removal targets an existing approval generation; its content is copied on chain.
pub fn encode_removal(target: &str, id: Uint256, amount: Uint256) -> Result<String> {
    if id == Uint256::ZERO || amount.0[..16].iter().any(|b| *b != 0) {
        return Err(CoreError("INVALID_INPUT"));
    }
    Ok(format!(
        "{}{}{}{}",
        selector("submitRemoval(address,uint256,uint256)"),
        crate::versioning::address_word(target)?,
        id.abi(),
        amount.abi()
    ))
}

pub fn claim_key(draft: &Draft) -> Result<String> {
    let mut raw = hex::decode(&hash(&draft.content_hash)?[2..])
        .map_err(|_| CoreError("INVALID_REFERENCE"))?;
    raw.extend(
        hex::decode(&hash(&draft.meta_hash)?[2..]).map_err(|_| CoreError("INVALID_REFERENCE"))?,
    );
    Ok(keccak256_hex(&raw))
}
/// Human authoring fields. Empty optional fields are omitted, as in the original publisher form.
#[derive(Clone, Debug, Default)]
pub struct AuthorFields {
    pub entry_type: String,
    pub title: String,
    pub description: String,
    pub topics: Vec<String>,
    pub language: String,
    pub content_type: String,
    pub source: String,
}
impl AuthorFields {
    pub fn field_issues(&self) -> Vec<crate::review::FieldIssue> {
        let topics = self
            .topics
            .iter()
            .map(|s| normalize_topic_text(s))
            .collect::<Vec<_>>();
        let optional = |s: &String| if s.is_empty() { None } else { Some(s.clone()) };
        let m = crate::review::Metadata {
            schema_version: 1,
            entry_type: self.entry_type.clone(),
            title: self.title.clone(),
            topics: topics.clone(),
            content_type: self.content_type.clone(),
            description: optional(&self.description),
            language: optional(&self.language),
            source: optional(&self.source),
        };
        let mut issues = crate::review::metadata_field_issues(&m);
        // New authoring requires a summary. Legacy metadata remains readable.
        if self.description.trim().is_empty() {
            issues.push(crate::review::FieldIssue {
                field: "description",
                code: "DESCRIPTION_REQUIRED",
            });
        }
        if topics
            .iter()
            .any(|t| !(1..=64).contains(&t.chars().count()))
        {
            issues.push(crate::review::FieldIssue {
                field: "topics",
                code: "TOPIC_LENGTH",
            });
        }
        if topics
            .iter()
            .enumerate()
            .any(|(i, t)| topics[..i].contains(t))
        {
            issues.push(crate::review::FieldIssue {
                field: "topics",
                code: "DUPLICATE_TOPICS",
            });
        }
        if self.metadata().is_err() {
            issues.push(crate::review::FieldIssue {
                field: "title",
                code: "METADATA_SIZE",
            });
        }
        issues
    }
    pub fn metadata(&self) -> Result<Value> {
        let total = self.entry_type.len()
            + self.title.len()
            + self.description.len()
            + self.topics.iter().map(String::len).sum::<usize>()
            + self.language.len()
            + self.content_type.len()
            + self.source.len();
        if total > crate::review::MAX_REVIEW_BYTES {
            return Err(CoreError("METADATA_TOO_LARGE"));
        }
        let mut value = serde_json::json!({"schemaVersion":1,"type":self.entry_type,"title":self.title,"topics":self.topics,"contentType":self.content_type});
        for (key, text) in [
            ("description", &self.description),
            ("language", &self.language),
            ("source", &self.source),
        ] {
            if !text.is_empty() {
                value[key] = Value::String(text.clone());
            }
        }
        Ok(value)
    }
}
