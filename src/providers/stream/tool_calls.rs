//! Tool calls while their response streams in. One policy for Chat Completions and Responses: a
//! position in the response and an ID each belong to one call until the response ends.

use super::*;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum ToolCallSource {
    #[default]
    Responses,
    ChatCompletions,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct PendingToolCall {
    pub(super) source: ToolCallSource,
    pub(super) position: Option<u64>,
    /// IDs of the item that holds the call. Some servers send another one when the item is done.
    item_ids: Vec<String>,
    /// Only an ID that the provider sent.
    call_id: Option<String>,
    /// Used if the provider never sends an ID.
    pub(super) fallback_id: Option<&'static str>,
    name: Option<String>,
    pub(super) arguments_text: String,
    argument_whitespace: ToolArgumentWhitespaceState,
    pub(super) emitted: bool,
    /// Whether the provider said that this is a function call. Other Responses items are listed
    /// too, because an ID can arrive before the type.
    is_call: bool,
    /// Whether its item was handed on for the history.
    item_saved: bool,
}

/// What an event says about the call that it belongs to.
#[derive(Clone, Copy)]
struct CallReference<'a> {
    source: ToolCallSource,
    position: Option<u64>,
    item_id: Option<&'a str>,
    call_id: Option<&'a str>,
}

/// Fails the response before any of its calls can run.
fn invalid_call(problem: std::fmt::Arguments<'_>) -> anyhow::Error {
    ProviderError::invalid_response(format!(
        "provider tool call {problem}; no tool of this response was run"
    ))
    .into()
}

fn is_blank(text: &str) -> bool {
    text.trim().is_empty()
}

impl PendingToolCall {
    /// The one call of the older function_call field, which has no ID.
    pub(super) fn legacy_function() -> Self {
        Self {
            source: ToolCallSource::ChatCompletions,
            fallback_id: Some("call_legacy_function_call"),
            is_call: true,
            ..Self::default()
        }
    }

    /// A result finds its call only by ID, so an unusable ID fails the response as soon as it is
    /// seen. A missing ID can still arrive.
    pub(super) fn set_id(&mut self, id: &str) -> anyhow::Result<bool> {
        if !is_usable_id(id) {
            return Err(invalid_call(format_args!("has a blank or redacted ID")));
        }
        set_once(&mut self.call_id, id, "ID")
    }

    pub(super) fn set_name(&mut self, name: &str) -> anyhow::Result<bool> {
        set_once(&mut self.name, name, "name")
    }

    /// Returns the call once, when its ID and name are known.
    pub(super) fn complete(&mut self) -> anyhow::Result<Option<ToolCall>> {
        let id = self.call_id.as_deref().or(self.fallback_id);
        let (false, Some(id), Some(name)) = (self.emitted, id, &self.name) else {
            return Ok(None);
        };
        let call = ToolCall {
            id: id.to_owned(),
            name: name.clone(),
            arguments: parse_arguments_text(&self.arguments_text)?,
        };
        self.emitted = true;
        Ok(Some(call))
    }

    /// At the end of a response, a call without an ID or a name can neither run nor be left out
    /// while the other calls run.
    pub(super) fn ensure_identified(&self) -> anyhow::Result<()> {
        if !self.is_call {
            return Ok(());
        }
        if self.name.is_none() {
            return Err(invalid_call(format_args!("has no name")));
        }
        if self.call_id.is_none() && self.fallback_id.is_none() {
            return Err(invalid_call(format_args!("has no ID")));
        }
        Ok(())
    }

    /// Whether repeated arguments mean the same. Repeats can leave them out.
    fn repeats_arguments(&self, arguments: Option<&Value>) -> bool {
        let text = arguments.map(arguments_as_text).unwrap_or_default();
        is_blank(&text)
            || matches!(
                (parse_arguments_text(&text), parse_arguments_text(&self.arguments_text)),
                (Ok(new), Ok(known)) if new == known
            )
    }

    pub(super) fn label(&self) -> String {
        self.call_id
            .as_ref()
            .or(self.item_ids.first())
            .cloned()
            .unwrap_or_else(|| match self.position {
                Some(position) => format!("position {position}"),
                None => "an unnamed call".to_owned(),
            })
    }
}

/// Returns whether the value is new. A call cannot change its identity.
fn set_once(field: &mut Option<String>, value: &str, what: &str) -> anyhow::Result<bool> {
    match field {
        Some(existing) if existing == value => Ok(false),
        Some(existing) => Err(invalid_call(format_args!(
            "changed its {what} from {existing} to {value}"
        ))),
        None => {
            *field = Some(value.to_owned());
            Ok(true)
        }
    }
}

impl StreamParser {
    /// The call that an event belongs to, or none if it starts a new one.
    fn find_call(&self, call: CallReference<'_>) -> anyhow::Result<Option<usize>> {
        let find = |is_match: &dyn Fn(&PendingToolCall) -> bool| {
            self.tool_calls
                .iter()
                .position(|pending| pending.source == call.source && is_match(pending))
        };
        let placed = call
            .position
            .and_then(|position| find(&|pending| pending.position == Some(position)));
        let named = call
            .item_id
            .and_then(|id| find(&|pending| pending.item_ids.iter().any(|known| known == id)));
        if let (Some(placed), Some(named)) = (placed, named)
            && placed != named
        {
            return Err(invalid_call(format_args!(
                "{} uses the position of {}",
                self.tool_calls[named].label(),
                self.tool_calls[placed].label()
            )));
        }
        if placed.is_some() {
            return Ok(placed);
        }
        let same_id = || {
            let id = call.call_id.or(call.item_id)?;
            find(&|pending| pending.call_id.as_deref() == Some(id))
        };
        let Some(index) = named.or_else(same_id) else {
            return Ok(None);
        };
        let known = &self.tool_calls[index];
        if call.position.is_none() || known.position.is_none() {
            return Ok(Some(index));
        }
        match call.source {
            ToolCallSource::ChatCompletions => Err(invalid_call(format_args!(
                "{} has two positions",
                known.label()
            ))),
            // Another item with the same call ID is a second call. Its ID fails the response.
            ToolCallSource::Responses => Ok(named),
        }
    }

    /// Takes one description of a call: a chunk, an event or a whole item. Returns whether it
    /// brought anything new.
    pub(super) fn collect_tool_call(
        &mut self,
        value: &Value,
        source: ToolCallSource,
        position: Option<u64>,
        event_is_complete: bool,
        raw_arguments_can_complete: bool,
        calls: &mut Vec<ToolCall>,
    ) -> anyhow::Result<bool> {
        let item_type = value
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let is_chat = source == ToolCallSource::ChatCompletions;
        let is_arguments = item_type.starts_with("response.function_call_arguments.");
        let function = value.get("function");
        // Some Chat servers repeat the ID as blank text in later chunks of a call.
        let is_repeat = is_chat
            && position.is_some()
            && self
                .tool_calls
                .iter()
                .any(|pending| pending.source == source && pending.position == position);
        let item_id = value
            .get("item_id")
            .or_else(|| value.get("id"))
            .and_then(Value::as_str)
            .filter(|id| !is_blank(id) || (is_chat && !is_repeat));
        let call_id = value
            .get("call_id")
            .or_else(|| function.and_then(|function| function.get("call_id")))
            .and_then(Value::as_str)
            .filter(|id| !(is_repeat && is_blank(id)));
        // A blank name is a missing one: it can still arrive.
        let name = value
            .get("name")
            .or_else(|| function.and_then(|function| function.get("name")))
            .and_then(Value::as_str)
            .filter(|name| !is_blank(name));
        let raw_arguments = value
            .get("arguments")
            .or_else(|| function.and_then(|function| function.get("arguments")));
        let has_id = item_id.is_some() || call_id.is_some();
        let is_call = matches!(item_type, "function_call" | "function")
            || (is_chat
                && (has_id
                    || name.is_some()
                    || raw_arguments.is_some_and(|text| !arguments_as_text(text).is_empty())));

        let found = match self.find_call(CallReference {
            source,
            position,
            item_id: item_id.filter(|id| !is_blank(id)),
            call_id,
        }) {
            // Text and other items can point anywhere. They never become a call.
            Err(_) if !is_call && !is_arguments => return Ok(false),
            found => found?,
        };
        let mut progress = found.is_none();
        let index = match found {
            Some(index) => index,
            None if has_id || is_chat && (is_call || position.is_some()) => {
                self.tool_calls.push(PendingToolCall {
                    source,
                    ..PendingToolCall::default()
                });
                self.tool_calls.len() - 1
            }
            None => return Ok(false),
        };
        let new_id = call_id.or(item_id.filter(|id| id.starts_with("call_")));
        if let Some(id) = new_id
            && (is_call || self.tool_calls[index].is_call)
            && self.tool_calls.iter().enumerate().any(|(other, pending)| {
                other != index
                    && pending.source == source
                    && pending.is_call
                    && pending.call_id.as_deref() == Some(id)
            })
        {
            return Err(invalid_call(format_args!("ID {id} is used by two calls")));
        }
        let pending = &mut self.tool_calls[index];
        pending.is_call |= is_call;
        pending.position = pending.position.or(position);
        if let Some(call_id) = call_id {
            progress |= pending.set_id(call_id)?;
        }
        if let Some(item_id) = item_id {
            let is_known = pending.item_ids.iter().any(|known| known == item_id);
            if is_call
                && !is_known
                && !pending.item_ids.is_empty()
                && pending.call_id.is_some()
                && (call_id.is_none()
                    || pending.emitted && !pending.repeats_arguments(raw_arguments))
            {
                return Err(invalid_call(format_args!(
                    "{} was replaced by {item_id}",
                    pending.label()
                )));
            }
            // Only items name themselves. Deltas can carry a new ID each time.
            if !is_known && !is_blank(item_id) && (is_call || pending.item_ids.is_empty()) {
                pending.item_ids.push(item_id.to_owned());
            }
            if pending.call_id.is_none() && (is_chat || item_id.starts_with("call_")) {
                progress |= pending.set_id(item_id)?;
            }
        }
        if let Some(name) = name {
            progress |= pending.set_name(name)?;
        }
        if item_type == "response.function_call_arguments.delta" {
            if let Some(delta) = value.get("delta").and_then(Value::as_str) {
                progress |= Self::push_tool_arguments_delta(pending, delta)?;
            }
            return Ok(progress);
        }
        if let Some(arguments) = raw_arguments {
            let text = arguments_as_text(arguments);
            progress |= if raw_arguments_can_complete {
                Self::set_tool_arguments_text(pending, text)?
            } else {
                Self::push_tool_arguments_delta(pending, &text)?
            };
        }
        let is_complete =
            event_is_complete || (raw_arguments_can_complete && raw_arguments.is_some());
        if is_complete && let Some(call) = pending.complete()? {
            progress = true;
            calls.push(call);
        }
        Ok(progress)
    }

    /// Whether a finished Responses call item is the first one of its call. Without a call ID,
    /// nothing could use it.
    pub(super) fn is_first_item_of_call(&mut self, item: &Value, position: Option<u64>) -> bool {
        let text = |field: &str| item.get(field).and_then(Value::as_str);
        let Some(call_id) = text("call_id").filter(|id| !is_blank(id)) else {
            return false;
        };
        let found = self.find_call(CallReference {
            source: ToolCallSource::Responses,
            position,
            item_id: text("id").filter(|id| !is_blank(id)),
            call_id: Some(call_id),
        });
        match found {
            Ok(Some(index)) => !std::mem::replace(&mut self.tool_calls[index].item_saved, true),
            _ => false,
        }
    }

    /// IDs of the function calls that a Responses stream has announced.
    pub(super) fn response_call_ids(&self) -> Vec<String> {
        self.tool_calls
            .iter()
            .filter(|pending| pending.source == ToolCallSource::Responses && pending.is_call)
            .filter_map(|pending| pending.call_id.clone())
            .collect()
    }

    /// A completed Responses stream has finished every call that it announced.
    pub(super) fn ensure_response_calls_finished(&self) -> anyhow::Result<()> {
        for pending in &self.tool_calls {
            if pending.source == ToolCallSource::Responses && pending.is_call && !pending.emitted {
                pending.ensure_identified()?;
                return Err(invalid_call(format_args!(
                    "{} was never finished",
                    pending.label()
                )));
            }
        }
        Ok(())
    }

    pub(super) fn push_tool_arguments_delta(
        pending: &mut PendingToolCall,
        delta: &str,
    ) -> anyhow::Result<bool> {
        if delta.is_empty() {
            return Ok(false);
        }
        let next_len = pending.arguments_text.len().saturating_add(delta.len());
        ensure_arguments_within_limit(next_len)?;
        let semantic_progress = pending.argument_whitespace.observe(
            delta,
            pending.arguments_text.len(),
            pending.name.as_deref(),
        )?;
        pending.arguments_text.push_str(delta);
        Ok(semantic_progress)
    }

    pub(super) fn set_tool_arguments_text(
        pending: &mut PendingToolCall,
        arguments_text: String,
    ) -> anyhow::Result<bool> {
        ensure_arguments_within_limit(arguments_text.len())?;
        if pending.arguments_text == arguments_text {
            return Ok(false);
        }
        let mut argument_whitespace = ToolArgumentWhitespaceState::default();
        let semantic_progress =
            argument_whitespace.observe(&arguments_text, 0, pending.name.as_deref())?;
        pending.arguments_text = arguments_text;
        pending.argument_whitespace = argument_whitespace;
        Ok(semantic_progress)
    }
}

fn ensure_arguments_within_limit(bytes: usize) -> anyhow::Result<()> {
    if bytes <= MAX_TOOL_ARGUMENT_BYTES {
        return Ok(());
    }
    Err(ProviderError::stream_terminal(format!(
        "provider tool call arguments exceeded maximum size of {MAX_TOOL_ARGUMENT_BYTES} bytes"
    ))
    .into())
}

pub(super) fn arguments_as_text(arguments: &Value) -> String {
    match arguments {
        Value::String(text) => text.clone(),
        value => value.to_string(),
    }
}
