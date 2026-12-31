//! Look up only reviewed routes in the embedded snapshot. Never traverse
//! another concept's paths recursively or infer a tag from a query alias.
use super::Query;
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
use swarm_core::search::normalize_topic;

#[derive(Deserialize)]
struct Vocabulary {
    schema: u8,
    version: u8,
    concepts: BTreeMap<String, Concept>,
}

#[derive(Deserialize)]
struct Concept {
    label: String,
    aliases: Vec<String>,
    topics: Vec<String>,
    paths: Vec<Vec<String>>,
}

pub(super) struct Topic {
    pub key: String,
    pub name: String,
    // One approved tag may serve several distinct reader interests.
    pub reasons: Vec<(usize, String)>,
}

pub(super) fn expand(query: &Query) -> Option<Vec<Topic>> {
    let v: Vocabulary =
        serde_json::from_slice(include_bytes!(concat!(env!("OUT_DIR"), "/vocabulary.json")))
            .ok()?;
    if (v.schema, v.version) != (1, 1) {
        return None;
    }
    let mut names = BTreeMap::new();
    for (id, concept) in &v.concepts {
        for term in
            std::iter::once(concept.label.to_lowercase()).chain(concept.aliases.iter().cloned())
        {
            if names.insert(term, id).is_some() {
                return None;
            }
        }
    }
    let mut interests = BTreeSet::new();
    let mut result: Vec<Topic> = Vec::new();
    for (interest, input) in query.names.iter().enumerate() {
        let Some(&id) = names.get(input) else {
            continue;
        };
        if !interests.insert(id) {
            continue;
        }
        let concept = &v.concepts[id];
        for target in std::iter::once(Some(id)).chain(concept.paths.iter().map(|p| p.last())) {
            let target = v.concepts.get(target?)?;
            for expression in &target.topics {
                let (normalized, key) = normalize_topic(expression).ok()?;
                if &normalized != expression {
                    return None;
                }
                if query.topics.contains(&key) {
                    continue;
                }
                let reason = (interest, format!("“{input}” via “{expression}”"));
                if let Some(topic) = result.iter_mut().find(|t| t.key == key) {
                    topic.reasons.push(reason);
                } else {
                    result.push(Topic {
                        key,
                        name: normalized,
                        reasons: vec![reason],
                    });
                }
            }
        }
    }
    Some(result)
}
