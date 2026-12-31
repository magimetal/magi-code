//! Tells apart the calls of one conversation that share a provider call ID. Some providers restart
//! their IDs in each response or send none, so an ID is only unique within a turn.

use std::collections::{BTreeMap, HashMap, HashSet};

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::{ChatMessage, MessageOrigin, MessageRole, ProviderConversationItem};
use crate::output::REDACTION_MARKER;

struct Latest {
    number: usize,
    open: bool,
}

/// Feed items in conversation order. Equal `(id, number)` pairs are the same call.
#[derive(Default)]
pub(crate) struct CallOccurrences<'a> {
    latest: HashMap<&'a str, Latest>,
}

impl<'a> CallOccurrences<'a> {
    /// A call without a result yet can appear twice: in a Chat assistant message and as its own
    /// item. After its result, the same ID means a new call.
    pub(crate) fn call(&mut self, id: &'a str) -> usize {
        let latest = self.latest.entry(id).or_insert(Latest {
            number: 0,
            open: false,
        });
        if !latest.open {
            latest.number += 1;
            latest.open = true;
        }
        latest.number
    }

    /// A repeated result keeps the number of the call that is already answered.
    pub(crate) fn result(&mut self, id: &'a str) -> usize {
        let latest = self.latest.entry(id).or_insert(Latest {
            number: 1,
            open: false,
        });
        latest.open = false;
        latest.number
    }

    /// New input never arrives between a call and its result, so it ends calls that were left
    /// without one. Injected context can arrive there and ends nothing.
    pub(crate) fn message(&mut self, message: &ChatMessage) {
        if message.role == MessageRole::User && message.origin != MessageOrigin::Runtime {
            for latest in self.latest.values_mut() {
                latest.open = false;
            }
        }
    }
}

/// Whether an ID can tell its call from every other call. A blank ID cannot. Neither can one that
/// redaction changed in saved history, because different IDs can then look the same.
pub(crate) fn is_usable_id(id: &str) -> bool {
    !id.trim().is_empty() && !id.contains(REDACTION_MARKER)
}

/// The ID of a saved call, unless it is missing or unusable. No result can name such a call, so the
/// serializers leave it out: providers refuse a call without a result. Its saved result is sent as
/// a note.
pub(super) fn usable_id(id: &Value) -> Option<&str> {
    id.as_str().filter(|id| is_usable_id(id))
}

/// Picks an ID that no earlier call has and reserves it. A call keeps the provider's ID unless that
/// is taken, also by an ID made here. The choice depends only on earlier items, so a growing
/// conversation keeps its sent prefix. ASCII and short, as the Anthropic and OpenAI APIs need.
fn reserve(used: &mut HashSet<String>, id: &str, number: usize) -> String {
    let mut wire = id.to_owned();
    let mut number = number.max(2);
    while !used.insert(wire.clone()) {
        let digest = crate::support::hex::lower_hex(Sha256::digest(format!("{number}:{id}")));
        wire = format!("call_{}", &digest[..24]);
        number += 1;
    }
    wire
}

/// A call with the ID that is sent for it.
struct Sent<'a> {
    id: String,
    /// Where the call stands: item position, item and position in `tool_calls`.
    places: Vec<(usize, &'a Value, Option<usize>)>,
}

#[derive(Default)]
struct SentCalls<'a> {
    used: HashSet<String>,
    calls: HashMap<(&'a str, usize), Sent<'a>>,
}

impl<'a> SentCalls<'a> {
    fn get(&mut self, id: &'a str, number: usize) -> &mut Sent<'a> {
        self.calls.entry((id, number)).or_insert_with(|| Sent {
            id: reserve(&mut self.used, id, number),
            places: Vec::new(),
        })
    }
}

/// Replacements that give each answered call and its result an ID of their own. Empty if every ID
/// is already unique. IDs are reserved in call order, because results of parallel calls can arrive
/// in any order. A call without a result stays as it is: the serializers leave it out if its ID is
/// taken, as they do for a rejected duplicate.
pub(super) fn distinct_ids<'a>(
    items: impl Iterator<Item = &'a ProviderConversationItem>,
) -> BTreeMap<usize, ProviderConversationItem> {
    let mut calls = CallOccurrences::default();
    let mut sent = SentCalls::default();
    let mut replacements = BTreeMap::new();
    for (index, item) in items.enumerate() {
        let (id, result) = match item {
            ProviderConversationItem::Message(message) => {
                calls.message(message);
                continue;
            }
            ProviderConversationItem::ToolResult(result) => (result.call_id.as_str(), item),
            ProviderConversationItem::ResponseItem(value) => {
                match (value["type"].as_str(), value["role"].as_str()) {
                    (Some("function_call"), _) => {
                        if let Some(id) = value["call_id"].as_str() {
                            let call = sent.get(id, calls.call(id));
                            call.places.push((index, value, None));
                        }
                        continue;
                    }
                    (Some("function_call_output"), _) => {
                        let Some(id) = value["call_id"].as_str() else {
                            continue;
                        };
                        (id, item)
                    }
                    (_, Some("tool")) => {
                        let Some(id) = value["tool_call_id"].as_str() else {
                            continue;
                        };
                        (id, item)
                    }
                    (_, Some("assistant")) => {
                        let listed = value["tool_calls"].as_array().into_iter().flatten();
                        for (position, call) in listed.enumerate() {
                            if let Some(id) = call["id"].as_str() {
                                let call = sent.get(id, calls.call(id));
                                call.places.push((index, value, Some(position)));
                            }
                        }
                        continue;
                    }
                    _ => continue,
                }
            }
            _ => continue,
        };
        let call = sent.get(id, calls.result(id));
        if call.id == id {
            continue;
        }
        let id = call.id.clone();
        for (index, value, position) in std::mem::take(&mut call.places) {
            let replacement = replacements
                .entry(index)
                .or_insert_with(|| ProviderConversationItem::ResponseItem(value.clone()));
            if let ProviderConversationItem::ResponseItem(value) = replacement {
                match position {
                    Some(position) => value["tool_calls"][position]["id"] = json!(id),
                    None => value["call_id"] = json!(id),
                }
            }
        }
        let mut result = result.clone();
        match &mut result {
            ProviderConversationItem::ToolResult(result) => result.call_id = id,
            ProviderConversationItem::ResponseItem(value) if value["role"] == "tool" => {
                value["tool_call_id"] = json!(id);
            }
            ProviderConversationItem::ResponseItem(value) => value["call_id"] = json!(id),
            _ => {}
        }
        replacements.insert(index, result);
    }
    replacements
}
