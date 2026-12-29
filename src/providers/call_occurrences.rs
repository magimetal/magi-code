//! Tells apart the calls of one conversation that share a provider call ID. Some providers restart
//! their IDs in each response or send none, so an ID is only unique within a turn.

use std::collections::{BTreeMap, HashMap};

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::{ChatMessage, MessageOrigin, MessageRole, ProviderConversationItem};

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

/// The first call keeps its ID. Later ones get an ID that depends only on earlier items, so a
/// growing conversation keeps its sent prefix. ASCII and short, as the Anthropic and OpenAI APIs need.
fn wire_id(id: &str, number: usize) -> Option<String> {
    (number > 1).then(|| {
        let digest = crate::support::hex::lower_hex(Sha256::digest(format!("{number}:{id}")));
        format!("call_{}", &digest[..24])
    })
}

/// Replacements that give each answered call and its result an ID of their own. Empty without reuse.
/// A reused ID without a result stays as it is: one turn never runs an ID twice, so that call is a
/// rejected duplicate, which the serializers already leave out.
pub(super) fn distinct_ids<'a>(
    items: impl Iterator<Item = &'a ProviderConversationItem>,
) -> BTreeMap<usize, ProviderConversationItem> {
    let mut calls = CallOccurrences::default();
    // Calls that wait for their result: item position, item and position in `tool_calls`.
    let mut waiting = HashMap::<(&str, usize), Vec<(usize, &Value, Option<usize>)>>::new();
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
                            let call = (id, calls.call(id));
                            waiting.entry(call).or_default().push((index, value, None));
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
                                let call = (id, calls.call(id));
                                let entry = (index, value, Some(position));
                                waiting.entry(call).or_default().push(entry);
                            }
                        }
                        continue;
                    }
                    _ => continue,
                }
            }
            _ => continue,
        };
        let number = calls.result(id);
        let answered = waiting.remove(&(id, number)).unwrap_or_default();
        let Some(id) = wire_id(id, number) else {
            continue;
        };
        for (index, value, position) in answered {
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
