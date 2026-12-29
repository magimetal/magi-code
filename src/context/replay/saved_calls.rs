//! What the saved events of one turn prove about each tool call. A provider item is only a proposal.
//! The `tool_call` event is saved before dispatch, so it shows which call could have run.

use serde_json::Value;

use super::arguments_json_text;
use crate::{providers::parse_arguments_text, sessions::redact_json_value};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Progress {
    Proposed,
    /// A call with this ID and name started. Redaction hides whether it was this proposal.
    Unclear,
    Started,
    Answered,
}

struct SavedCall {
    id: String,
    name: String,
    arguments: String,
    progress: Progress,
    /// Positions of its own `function_call` items in the turn. Chat calls have none.
    places: Vec<usize>,
}

impl SavedCall {
    /// Compares with the arguments of a `tool_call` event. Items are redacted as text and events by
    /// field, and only some providers repair arguments, so both readings of the item count.
    fn has_arguments(&self, event: &Value) -> bool {
        let same = |arguments: Value| {
            // Read back once, like the event, so that long decimals round the same way.
            serde_json::from_str::<Value>(&redact_json_value(arguments).to_string())
                .is_ok_and(|arguments| arguments == *event)
        };
        serde_json::from_str(&self.arguments).is_ok_and(same)
            || parse_arguments_text(&self.arguments).is_ok_and(same)
    }

    /// Redaction can change an item so that it no longer equals its own call.
    fn is_redacted(&self) -> bool {
        self.arguments.contains("<redacted>")
    }

    fn did_not_start(&self) -> bool {
        matches!(self.progress, Progress::Proposed | Progress::Unclear)
    }
}

#[derive(Default)]
pub(super) struct SavedCalls(Vec<SavedCall>);

impl SavedCalls {
    /// Reads a Responses-style call item or the calls of a Chat assistant message. `place` is the
    /// position of the item in the turn.
    pub(super) fn proposed(&mut self, item: &Value, place: usize) {
        if item["type"] == "function_call" {
            self.push(&item["call_id"], item, Progress::Proposed, vec![place]);
        } else if item["role"] == "assistant" {
            for call in item["tool_calls"].as_array().into_iter().flatten() {
                self.push(&call["id"], &call["function"], Progress::Proposed, vec![]);
            }
        }
    }

    /// Finds the proposal that started by ID, name and arguments. Order proves nothing, because
    /// calls start when their arguments are complete and items are saved when they are complete.
    /// Returns false if no item of the turn is known to be this call.
    pub(super) fn started(&mut self, event: &Value) -> bool {
        let (id, name) = (text(&event["id"]), text(&event["name"]));
        let is_open = |call: &SavedCall| {
            call.progress == Progress::Proposed && call.id == id && call.name == name
        };
        if let Some(call) = self
            .0
            .iter_mut()
            .find(|call| is_open(call) && call.has_arguments(&event["arguments"]))
        {
            call.arguments = arguments_json_text(&event["arguments"]);
            call.progress = Progress::Started;
            return !call.places.is_empty();
        }
        // The others are readable and different, so they are not this call.
        for call in &mut self.0 {
            if is_open(call) && call.is_redacted() {
                call.progress = Progress::Unclear;
            }
        }
        self.push(&event["id"], event, Progress::Started, vec![]);
        false
    }

    pub(super) fn answered(&mut self, id: &str) {
        if let Some(call) = self
            .0
            .iter_mut()
            .rfind(|call| call.progress == Progress::Started && call.id == id)
        {
            call.progress = Progress::Answered;
        }
    }

    /// Whether the item at this position is a proposal that is not known to have started.
    pub(super) fn is_only_proposed(&self, place: usize) -> bool {
        self.0
            .iter()
            .any(|call| call.did_not_start() && call.places.contains(&place))
    }

    /// Name and arguments of each call that may have run without a saved result. A proposal without
    /// any `tool_call` event for its ID stays here, because nothing shows that it was refused.
    pub(super) fn unresolved(&self) -> impl Iterator<Item = (&str, &str)> {
        self.0
            .iter()
            .filter(|call| match call.progress {
                Progress::Proposed => !self.id_was_used(call),
                Progress::Started => true,
                Progress::Unclear | Progress::Answered => false,
            })
            .map(|call| (call.name.as_str(), call.arguments.as_str()))
    }

    /// Names of proposals that did not run, because another call of the turn has their ID.
    pub(super) fn not_run(&self) -> impl Iterator<Item = &str> {
        self.0
            .iter()
            .filter(|call| call.progress == Progress::Proposed && self.id_was_used(call))
            .map(|call| call.name.as_str())
    }

    /// Names of proposals that may be a call that started. The call itself is listed by its event.
    pub(super) fn unclear(&self) -> impl Iterator<Item = &str> {
        self.0
            .iter()
            .filter(|call| call.progress == Progress::Unclear)
            .map(|call| call.name.as_str())
    }

    fn id_was_used(&self, proposal: &SavedCall) -> bool {
        !proposal.id.trim().is_empty()
            && self
                .0
                .iter()
                .any(|call| !call.did_not_start() && call.id == proposal.id)
    }

    fn push(&mut self, id: &Value, call: &Value, progress: Progress, places: Vec<usize>) {
        let call = SavedCall {
            id: text(id).to_owned(),
            name: call["name"].as_str().unwrap_or("unknown").to_owned(),
            arguments: arguments_json_text(&call["arguments"]),
            progress,
            places,
        };
        // A response can hold the same call more than once. Until one starts, it is one call.
        // Redacted copies stay apart, because the original calls can differ.
        let copy = self.0.iter_mut().find(|other| {
            !call.id.trim().is_empty()
                && !call.is_redacted()
                && other.progress == call.progress
                && other.id == call.id
                && other.name == call.name
                && other.arguments == call.arguments
        });
        match copy {
            Some(copy) => copy.places.extend(call.places),
            None => self.0.push(call),
        }
    }
}

fn text(value: &Value) -> &str {
    value.as_str().unwrap_or_default()
}
