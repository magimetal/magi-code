//! What the saved events of one turn prove about each tool call. A provider item is only a proposal.
//! The `tool_call` event is saved before dispatch, so it shows which proposal could have run.

use serde_json::Value;

use super::arguments_json_text;

#[derive(PartialEq, Eq)]
enum Progress {
    Proposed,
    Started,
    Answered,
}

#[derive(PartialEq, Eq)]
struct SavedCall {
    id: String,
    name: String,
    arguments: String,
    progress: Progress,
}

#[derive(Default)]
pub(super) struct SavedCalls(Vec<SavedCall>);

impl SavedCalls {
    /// Reads a Responses-style call item or the calls of a Chat assistant message.
    pub(super) fn proposed(&mut self, item: &Value) {
        if item["type"] == "function_call" {
            self.push(&item["call_id"], item, Progress::Proposed);
        } else if item["role"] == "assistant" {
            for call in item["tool_calls"].as_array().into_iter().flatten() {
                self.push(&call["id"], &call["function"], Progress::Proposed);
            }
        }
    }

    /// Calls start in the order of their proposals, and a refused one ends the run. So the first open
    /// proposal with this ID is the one that started.
    pub(super) fn started(&mut self, event: &Value) {
        let id = text(&event["id"]);
        match self
            .0
            .iter_mut()
            .find(|call| call.progress == Progress::Proposed && call.id == id)
        {
            Some(call) => {
                call.name = text(&event["name"]).to_owned();
                call.arguments = arguments_json_text(&event["arguments"]);
                call.progress = Progress::Started;
            }
            None => self.push(&event["id"], event, Progress::Started),
        }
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

    /// Name and arguments of each call that may have run without a saved result. A proposal without
    /// any `tool_call` event for its ID stays here, because nothing shows that it was refused.
    pub(super) fn unresolved(&self) -> impl Iterator<Item = (&str, &str)> {
        self.0
            .iter()
            .filter(|call| match call.progress {
                Progress::Proposed => !self.id_was_used(call),
                Progress::Started => true,
                Progress::Answered => false,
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

    fn id_was_used(&self, proposal: &SavedCall) -> bool {
        !proposal.id.trim().is_empty()
            && self
                .0
                .iter()
                .any(|call| call.progress != Progress::Proposed && call.id == proposal.id)
    }

    fn push(&mut self, id: &Value, call: &Value, progress: Progress) {
        let call = SavedCall {
            id: text(id).to_owned(),
            name: call["name"].as_str().unwrap_or("unknown").to_owned(),
            arguments: arguments_json_text(&call["arguments"]),
            progress,
        };
        // A response can hold the same call more than once. Until one starts, it is one call.
        if call.id.trim().is_empty() || !self.0.contains(&call) {
            self.0.push(call);
        }
    }
}

fn text(value: &Value) -> &str {
    value.as_str().unwrap_or_default()
}
