//! What the saved events of one turn prove about its tool calls. A `tool_call` event is saved before
//! dispatch, so only that event shows that a call could have run, and with which arguments. A
//! provider item is a proposal. It explains the note, but it never stands in for a call that ran.

use std::{collections::HashSet, sync::OnceLock};

use regex::Regex;
use serde_json::{Value, json};

use super::arguments_json_text;
use crate::{
    output::{REDACTION_MARKER as REDACTED, is_credential_like_key},
    providers::{
        MessageRole, ProviderConversationItem, ProviderToolResult, call_occurrences::is_usable_id,
        parse_arguments_text,
    },
    sessions::redact_json_value,
};

/// Stands in for proposal arguments that cannot be rebuilt field by field.
const WITHHELD: &str = "[withheld, because they may contain secrets]";

/// Stands in for text inside the arguments that is not clearly harmless.
const WITHHELD_TEXT: &str = "[text withheld, because it may contain secrets]";

/// Stands in for one hidden value.
const HIDDEN: &str = "<redacted>";

struct Proposal {
    id: String,
    name: String,
    arguments: String,
    claude_tool_name: Value,
}

impl Proposal {
    /// The arguments as an event would show them. Only some providers repair arguments, so both
    /// readings count. They are read back once, like the event, so that long decimals round alike.
    fn readings(&self) -> impl Iterator<Item = Value> {
        let plain = serde_json::from_str(&self.arguments).ok();
        let repaired = parse_arguments_text(&self.arguments).ok();
        [plain, repaired]
            .into_iter()
            .flatten()
            .filter_map(|value| serde_json::from_str(&redact_json_value(value).to_string()).ok())
    }

    /// The arguments for the note. Items are redacted as text, which leaves some secret fields
    /// readable and can move a value under another key. So the arguments are shown only if that
    /// changed nothing and their fields can still be read and hidden one by one.
    fn shown_arguments(&self) -> String {
        self.readings()
            .next()
            .filter(|_| !self.arguments.contains(REDACTED))
            .map_or_else(|| WITHHELD.to_owned(), |value| safe_arguments(&value))
    }

    fn equals(&self, call: &StartedCall) -> bool {
        self.readings().any(|arguments| arguments == call.arguments)
    }

    /// Items are redacted as text and events by field, so the two can hide different parts of the
    /// same call. A redacted proposal is ruled out only by what both still show.
    fn may_be(&self, call: &StartedCall) -> bool {
        if self.id != call.id || self.name != call.name {
            return false;
        }
        if !self.arguments.contains(REDACTED) {
            return self.equals(call);
        }
        let mut readings = self.readings().peekable();
        readings.peek().is_none() || readings.any(|arguments| agree(&arguments, &call.arguments))
    }
}

/// Arguments that may be sent again. Saved redaction hides one word under some secret-like names, so
/// more of a secret can be left. Values under such a name, and values that stand next to one, are
/// hidden here. Text is sent only if it is clearly harmless: it holds no redacted part and no
/// secret-like name, unless the whole text is that one name.
fn safe_arguments(arguments: &Value) -> String {
    arguments_json_text(&hide_secrets(arguments))
}

fn hide_secrets(value: &Value) -> Value {
    match value {
        Value::Object(fields) => {
            // {"name": "Authorization", "Value": ...}: the name stays, all other values are hidden.
            // A key that names a secret never keeps its value, also if the value looks like a name.
            let name_key = fields
                .iter()
                .filter(|(key, value)| !mentions_secret(key) && is_secret_name(value))
                .map(|(key, _)| key)
                .min_by_key(|key| !matches!(key.to_ascii_lowercase().as_str(), "name" | "key"));
            fields
                .iter()
                .map(|(key, value)| {
                    let value = if Some(key) == name_key {
                        value.clone()
                    } else if (name_key.is_some() || mentions_secret(key)) && !value.is_null() {
                        json!(HIDDEN)
                    } else {
                        hide_secrets(value)
                    };
                    let key = if may_hold_secret(key) {
                        WITHHELD_TEXT
                    } else {
                        key
                    };
                    (key.to_owned(), value)
                })
                .collect()
        }
        Value::Array(items) => {
            // ["--password", ...]: the option stays, all other items are hidden, also items that
            // look like names.
            let is_option = |item: &Value| {
                is_secret_name(item) && item.as_str().is_some_and(|text| text.starts_with('-'))
            };
            let kept = items
                .iter()
                .position(is_option)
                .or_else(|| items.iter().position(is_secret_name));
            items
                .iter()
                .enumerate()
                .map(|(place, item)| match kept {
                    Some(kept) if kept == place => item.clone(),
                    Some(_) => json!(HIDDEN),
                    None => hide_secrets(item),
                })
                .collect()
        }
        Value::String(text) => match serde_json::from_str::<Value>(text) {
            Ok(inner) if inner.is_object() || inner.is_array() || inner.is_string() => {
                let safe = hide_secrets(&inner);
                // Text without a secret keeps its own spacing and number format. Parsing drops
                // repeated keys, so the text itself has to be harmless too.
                if safe == inner && !may_hold_secret(text) {
                    value.clone()
                } else {
                    json!(safe.to_string())
                }
            }
            // The end of a secret is not certain here, so no part of the text is safe to keep.
            _ if may_hold_secret(text) => json!(WITHHELD_TEXT),
            _ => value.clone(),
        },
        _ => value.clone(),
    }
}

/// Whether a value is only the name of a secret or of its option, as in a list of command
/// arguments. Any other character can join the name to a value.
fn is_secret_name(value: &Value) -> bool {
    static NAME: OnceLock<Regex> = OnceLock::new();
    let name = NAME.get_or_init(|| Regex::new("^-*[A-Za-z0-9_-]+$").unwrap());
    value
        .as_str()
        .is_some_and(|text| name.is_match(text) && mentions_secret(text))
}

/// Whether text can hold a secret or the rest of one. A redacted part does not show where the
/// secret ended. A secret-like name can stand next to its value in any notation, so it is harmless
/// only when it is the whole text.
fn may_hold_secret(text: &str) -> bool {
    static NAME: OnceLock<Regex> = OnceLock::new();
    static ESCAPE: OnceLock<Regex> = OnceLock::new();
    if text == HIDDEN {
        return false;
    }
    if text.contains(REDACTED) {
        return true;
    }
    if is_secret_name(&json!(text)) {
        return false;
    }
    let name = NAME.get_or_init(|| Regex::new("[A-Za-z0-9_-]+").unwrap());
    let escape =
        ESCAPE.get_or_init(|| Regex::new(r"\\+(?:u00([0-7][0-9A-Fa-f])|[nrtbf])").unwrap());
    // Escaped text can join a name to the letter of an escape, so both forms are read.
    let plain = escape.replace_all(text, |found: &regex::Captures<'_>| match found.get(1) {
        Some(code) => {
            let code = u8::from_str_radix(code.as_str(), 16).expect("two hex digits");
            char::from(code).to_string()
        }
        None => " ".to_owned(),
    });
    [text, plain.as_ref()].into_iter().any(|form| {
        name.find_iter(form)
            .any(|found| mentions_secret(found.as_str()))
    })
}

/// Whether a name holds a secret-like name as a part, as in db_password_hint or dbPassword.
fn mentions_secret(name: &str) -> bool {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut after_lower = false;
    for letter in name.chars() {
        let starts_word = letter.is_ascii_uppercase() && after_lower;
        if matches!(letter, '_' | '-') || starts_word {
            if !word.is_empty() {
                words.push(std::mem::take(&mut word));
            }
            after_lower = false;
            if !starts_word {
                continue;
            }
        }
        after_lower = letter.is_ascii_lowercase() || letter.is_ascii_digit();
        word.push(letter.to_ascii_lowercase());
    }
    if !word.is_empty() {
        words.push(word);
    }
    // The longest secret-like name has four words.
    (0..words.len()).any(|start| {
        (start + 1..=words.len().min(start + 4))
            .any(|end| is_credential_like_key(&words[start..end].join("_")))
    })
}

/// Whether two redacted forms can come from the same value.
fn agree(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::String(a), Value::String(b)) => {
            let ((a_start, a_end), (b_start, b_end)) = match (visible_ends(a), visible_ends(b)) {
                (None, None) => return a == b,
                (a_ends, b_ends) => (a_ends.unwrap_or((a, a)), b_ends.unwrap_or((b, b))),
            };
            (a_start.starts_with(b_start) || b_start.starts_with(a_start))
                && (a_end.ends_with(b_end) || b_end.ends_with(a_end))
        }
        // Text redaction can swallow the border between two fields. Then nothing can be compared.
        (Value::Array(a), Value::Array(b)) => {
            a.len() != b.len() || a.iter().zip(b).all(|(a, b)| agree(a, b))
        }
        (Value::Object(a), Value::Object(b)) => {
            a.len() != b.len()
                || a.keys().any(|key| !b.contains_key(key))
                || a.iter().all(|(key, a)| agree(a, &b[key]))
        }
        _ => a == b,
    }
}

/// The text before the first and after the last redaction.
fn visible_ends(text: &str) -> Option<(&str, &str)> {
    let last = text.rfind(REDACTED)?;
    let end = last + text[last..].find('>')? + 1;
    Some((&text[..text.find(REDACTED)?], &text[end..]))
}

enum Outcome {
    NotSaved,
    /// The result and its position in the turn.
    Saved(usize, ProviderToolResult),
    /// A saved result belongs to this call or to another one with the same unusable ID.
    Unclear,
}

struct StartedCall {
    id: String,
    name: String,
    arguments: Value,
    /// Number of proposals saved before it started. A later proposal cannot be this call.
    proposals: usize,
    /// Where the call stands in the turn: after the response that proposed it.
    place: usize,
    outcome: Outcome,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Fate {
    /// No event shows whether it started.
    Unknown,
    Started,
    /// Another call has its ID.
    Refused,
    /// Saved redaction hides whether it is the call that started.
    Unclear,
}

#[derive(Default)]
pub(super) struct SavedCalls {
    proposals: Vec<Proposal>,
    started: Vec<StartedCall>,
    /// Results that several calls could own.
    unmatched: Vec<ProviderToolResult>,
    /// End of the latest proposed calls. All calls of one response start there.
    batch_end: Option<usize>,
}

impl SavedCalls {
    /// Reads a Responses-style call item or the calls of a Chat assistant message.
    pub(super) fn proposed(&mut self, item: &Value, place: usize) {
        let before = self.proposals.len();
        let mut push = |id: &Value, call: &Value| {
            self.proposals.push(Proposal {
                id: text(id).to_owned(),
                name: name(call),
                arguments: arguments_json_text(&call["arguments"]),
                claude_tool_name: item["claude_tool_name"].clone(),
            });
        };
        if item["type"] == "function_call" {
            push(&item["call_id"], item);
        } else if item["role"] == "assistant" {
            for call in item["tool_calls"].as_array().into_iter().flatten() {
                push(&call["id"], &call["function"]);
            }
        }
        self.batch_end = (self.proposals.len() > before).then_some(place + 1);
    }

    pub(super) fn started(&mut self, event: &Value, place: usize) {
        let id = text(&event["id"]);
        // Some responses save no proposal for their calls.
        let proposed = self.proposals.iter().any(|proposal| proposal.id == id);
        self.started.push(StartedCall {
            id: id.to_owned(),
            name: name(event),
            arguments: event["arguments"].clone(),
            proposals: self.proposals.len(),
            place: self.batch_end.filter(|_| proposed).unwrap_or(place),
            outcome: Outcome::NotSaved,
        });
    }

    /// Gives a result to the one call that can own it. Usable IDs are unique among the calls that
    /// started. Several calls can share an unusable one: redaction can save different IDs as the
    /// same text, and older versions also ran calls with a blank ID.
    pub(super) fn answered(&mut self, result: ProviderToolResult, place: usize) {
        let mut owners: Vec<_> = self
            .started
            .iter_mut()
            .filter(|call| call.id == result.call_id && !matches!(call.outcome, Outcome::Saved(..)))
            .collect();
        if owners.iter().any(|call| call.name == result.tool_name) {
            owners.retain(|call| call.name == result.tool_name);
        }
        match owners.as_mut_slice() {
            [call] if is_usable_id(&call.id) || call.name == result.tool_name => {
                call.outcome = Outcome::Saved(place, result);
            }
            calls => {
                for call in calls {
                    call.outcome = Outcome::Unclear;
                }
                self.unmatched.push(result);
            }
        }
    }

    /// The turn as it is known to have happened: its messages, and each recorded call that has a
    /// saved result. Proposals and unanswered calls are left out.
    pub(super) fn history(
        &self,
        items: &[ProviderConversationItem],
    ) -> Vec<ProviderConversationItem> {
        let mut ids: HashSet<_> = self.started.iter().map(|call| call.id.clone()).collect();
        let mut history: Vec<_> = items
            .iter()
            .enumerate()
            .filter(|(_, item)| match item {
                ProviderConversationItem::ReasoningSelection { .. } => true,
                ProviderConversationItem::Message(message) => {
                    matches!(message.role, MessageRole::User | MessageRole::Assistant)
                }
                _ => false,
            })
            .map(|(place, item)| (place, true, item.clone()))
            .collect();
        for call in &self.started {
            let Outcome::Saved(place, result) = &call.outcome else {
                continue;
            };
            let mut result = result.clone();
            if !is_usable_id(&call.id) {
                result.call_id = (1..)
                    .map(|number| format!("call_saved_{number}"))
                    .find(|id| ids.insert(id.clone()))
                    .expect("an unused ID exists");
            }
            history.push((call.place, false, self.call_item(call, &result.call_id)));
            history.push((*place, true, ProviderConversationItem::ToolResult(result)));
        }
        // Calls come before the item that follows their response.
        history.sort_by_key(|(place, after_calls, _)| (*place, *after_calls));
        history.into_iter().map(|(_, _, item)| item).collect()
    }

    fn call_item(&self, call: &StartedCall, id: &str) -> ProviderConversationItem {
        let mut item = json!({
            "type": "function_call",
            "call_id": id,
            "name": call.name,
            "arguments": safe_arguments(&call.arguments),
            "status": "completed",
        });
        // Claude needs the name that it used, also for a call that magi-code rejected.
        if let Some(proposal) = self.proposals.iter().find(|proposal| {
            proposal.id == call.id
                && proposal.name == call.name
                && !proposal.claude_tool_name.is_null()
        }) {
            item["claude_tool_name"] = proposal.claude_tool_name.clone();
        }
        ProviderConversationItem::ResponseItem(item)
    }

    /// Name and arguments of each call that may have run without a saved result. A proposal without
    /// any event for its ID is listed too, because nothing shows that it was refused.
    pub(super) fn unresolved(&self) -> impl Iterator<Item = (&str, String)> {
        let started = self
            .started
            .iter()
            .filter(|call| matches!(call.outcome, Outcome::NotSaved))
            .map(|call| (call.name.as_str(), safe_arguments(&call.arguments)));
        let mut seen = HashSet::new();
        let proposed = self
            .with_fate(Fate::Unknown)
            // A response can hold the same call more than once.
            .filter(move |call| {
                !is_usable_id(&call.id) || seen.insert((&call.id, &call.name, &call.arguments))
            })
            .map(|call| (call.name.as_str(), call.shown_arguments()));
        started.chain(proposed)
    }

    /// Names of proposals that did not run, because another call of the turn has their ID.
    pub(super) fn refused(&self) -> impl Iterator<Item = &str> {
        self.with_fate(Fate::Refused).map(|call| call.name.as_str())
    }

    /// Names of proposals that may be a call that started. The call itself is known by its event.
    pub(super) fn unclear(&self) -> impl Iterator<Item = &str> {
        self.with_fate(Fate::Unclear).map(|call| call.name.as_str())
    }

    /// Calls that may own an unmatched result.
    pub(super) fn unmatched_calls(&self) -> impl Iterator<Item = (&str, String)> {
        self.started
            .iter()
            .filter(|call| matches!(call.outcome, Outcome::Unclear))
            .map(|call| (call.name.as_str(), safe_arguments(&call.arguments)))
    }

    pub(super) fn unmatched_results(&self) -> impl Iterator<Item = &ProviderToolResult> {
        self.unmatched.iter()
    }

    pub(super) fn matched_results(&self) -> impl Iterator<Item = &ProviderToolResult> {
        self.started.iter().filter_map(|call| match &call.outcome {
            Outcome::Saved(_, result) => Some(result),
            _ => None,
        })
    }

    fn with_fate(&self, fate: Fate) -> impl Iterator<Item = &Proposal> {
        self.proposals
            .iter()
            .enumerate()
            .filter(move |(index, proposal)| self.fate(*index, proposal) == fate)
            .map(|(_, proposal)| proposal)
    }

    /// Compares by ID, name and arguments. The order inside a response proves nothing, because
    /// calls start when their arguments are complete and items are saved when they are complete.
    fn fate(&self, index: usize, proposal: &Proposal) -> Fate {
        let started = self
            .started
            .iter()
            .find(|call| index < call.proposals && proposal.may_be(call));
        if let Some(call) = started {
            let candidates: Vec<_> = self.proposals[..call.proposals]
                .iter()
                .filter(|other| other.may_be(call))
                .collect();
            // Different calls can look alike once they are redacted. Copies are one call, unless
            // their ID is unusable: then each copy needs a started call of its own.
            let one_call = if is_usable_id(&call.id) {
                candidates.len() == 1
                    || !call.arguments.to_string().contains(REDACTED)
                    || candidates.iter().all(|other| {
                        other.arguments == proposal.arguments && !other.arguments.contains(REDACTED)
                    })
            } else {
                let starts = self.started.iter().filter(|call| proposal.may_be(call));
                candidates.len() <= starts.count()
            };
            if one_call && candidates.iter().all(|other| other.equals(call)) {
                Fate::Started
            } else {
                Fate::Unclear
            }
        } else if is_usable_id(&proposal.id)
            && self.started.iter().any(|call| call.id == proposal.id)
        {
            Fate::Refused
        } else {
            Fate::Unknown
        }
    }
}

fn text(value: &Value) -> &str {
    value.as_str().unwrap_or_default()
}

fn name(call: &Value) -> String {
    call["name"].as_str().unwrap_or("unknown").to_owned()
}
