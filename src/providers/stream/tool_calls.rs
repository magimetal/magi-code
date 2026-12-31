//! Tool calls while their response streams in. One policy for Chat Completions and Responses: a
//! position in the response and an ID each belong to one call until the response ends. Every
//! declared call and every argument event is accounted for until then, and complete arguments
//! cannot change. A call is complete only by evidence of its own: an item of another type never
//! finishes it. Complete calls wait in the parser, which releases them only after the whole
//! response was checked.

use super::*;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum ToolCallSource {
    #[default]
    Responses,
    ChatCompletions,
}

/// How much of a call a description holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Stage {
    Part,
    Whole,
    /// Whole, in the final output, which repeats the streamed calls.
    Final,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct PendingToolCall {
    pub(super) source: ToolCallSource,
    pub(super) position: Option<u64>,
    /// IDs of the item that holds the call. Some servers send another one when the item is done.
    item_ids: Vec<String>,
    /// Only an ID that the provider sent.
    call_id: Option<String>,
    /// Used if the provider never sends an ID. Each call gets its own, so that calls of different
    /// responses never share one.
    synthetic_id: Option<String>,
    /// The call of the older function_call field.
    pub(super) is_legacy: bool,
    name: Option<String>,
    pub(super) arguments_text: String,
    argument_whitespace: ToolArgumentWhitespaceState,
    /// Open until the provider has sent all of them. From then on they cannot change.
    arguments: ArgumentState,
    /// Set when the call is fully known. It is released only when the whole response is valid.
    pub(super) is_complete: bool,
    /// Whether the provider declared a call here: by an item of a call or by its arguments.
    pub(super) is_call: bool,
    /// Whether a finished item of a call described it. An announcement of an item and arguments
    /// alone never make a call that can run.
    has_item: bool,
    /// Whether its item was handed on for the history.
    item_saved: bool,
    /// Whether the final output has repeated it.
    pub(super) is_listed: bool,
}

/// What is known about the arguments of a call.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
enum ArgumentState {
    /// More of them can still arrive, and a whole description can still replace them.
    #[default]
    Open,
    /// The provider has sent all of them, as valid JSON. From then on they cannot change.
    Complete(Value),
    /// A whole Chat description gave all of them, but they are no valid JSON. They cannot change
    /// either. Whether they fail the response is decided at its end: a cut response runs none of
    /// its calls.
    Malformed,
}

/// What an event says about the call that it belongs to.
#[derive(Clone, Copy)]
struct CallReference<'a> {
    source: ToolCallSource,
    position: Option<u64>,
    item_id: Option<&'a str>,
    call_id: Option<&'a str>,
}

impl CallReference<'_> {
    fn label(&self) -> String {
        match (self.call_id.or(self.item_id), self.position) {
            (Some(id), _) => id.to_owned(),
            (None, Some(position)) => format!("at position {position}"),
            (None, None) => "without an ID".to_owned(),
        }
    }
}

/// Fails the response before any of its calls can run.
pub(super) fn invalid_call(problem: std::fmt::Arguments<'_>) -> anyhow::Error {
    ProviderError::invalid_response(format!(
        "provider tool call {problem}; no tool of this response was run"
    ))
    .into()
}

pub(super) fn is_blank(text: &str) -> bool {
    text.trim().is_empty()
}

impl PendingToolCall {
    /// The one call of the older function_call field. It often has no ID.
    pub(super) fn legacy_function() -> Self {
        Self {
            source: ToolCallSource::ChatCompletions,
            synthetic_id: Some(format!("call_legacy_{}", uuid::Uuid::new_v4().simple())),
            is_legacy: true,
            is_call: true,
            has_item: true,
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

    /// Whether arguments text says nothing else than the arguments that can no longer change.
    /// Repeats can leave them out. Open arguments agree with any text, because it can still
    /// replace them.
    fn agrees_with(&self, text: &str) -> bool {
        is_blank(text)
            || match &self.arguments {
                ArgumentState::Open => true,
                ArgumentState::Complete(arguments) => {
                    parse_arguments_text(text).is_ok_and(|repeated| repeated == *arguments)
                }
                ArgumentState::Malformed => text == self.arguments_text,
            }
    }

    /// What the call says about its arguments so far, if anything: valid JSON, or the text that
    /// is not valid yet.
    fn argument_evidence(&self) -> Option<Result<Value, &str>> {
        match &self.arguments {
            ArgumentState::Complete(arguments) => Some(Ok(arguments.clone())),
            _ if is_blank(&self.arguments_text) => None,
            _ => Some(
                parse_arguments_text(&self.arguments_text)
                    .map_err(|_| self.arguments_text.as_str()),
            ),
        }
    }

    /// Takes the next part of the arguments, or all of them. Returns whether it brought anything
    /// new.
    pub(super) fn add_arguments(&mut self, text: &str, is_whole: bool) -> anyhow::Result<bool> {
        if self.arguments != ArgumentState::Open {
            if self.agrees_with(text) {
                return Ok(false);
            }
            return Err(invalid_call(format_args!(
                "{} changed its arguments after they were complete",
                self.label()
            )));
        }
        if is_whole {
            let is_left_out = is_blank(text) && !is_blank(&self.arguments_text);
            if is_left_out || text == self.arguments_text {
                return Ok(false);
            }
            self.arguments_text.clear();
            self.argument_whitespace = ToolArgumentWhitespaceState::default();
        }
        let known_bytes = self.arguments_text.len();
        ensure_arguments_within_limit(known_bytes.saturating_add(text.len()))?;
        let progress = self
            .argument_whitespace
            .observe(text, known_bytes, self.name.as_deref())?;
        self.arguments_text.push_str(text);
        Ok(progress)
    }

    pub(super) fn complete_arguments(&mut self) -> anyhow::Result<()> {
        if !matches!(self.arguments, ArgumentState::Complete(_)) {
            self.arguments = ArgumentState::Complete(parse_arguments_text(&self.arguments_text)?);
        }
        Ok(())
    }

    /// A whole Chat description gave all arguments. Malformed ones fail the response only when it
    /// completes without a cut, which can still arrive in a later chunk.
    pub(super) fn close_arguments(&mut self) {
        if self.arguments == ArgumentState::Open {
            self.arguments = match parse_arguments_text(&self.arguments_text) {
                Ok(arguments) => ArgumentState::Complete(arguments),
                Err(_) => ArgumentState::Malformed,
            };
        }
    }

    /// Returns the call once, when an item of a call, its ID, its name and its arguments are
    /// known.
    pub(super) fn complete(&mut self) -> Option<ToolCall> {
        if self.is_complete || !self.has_item {
            return None;
        }
        let id = self.call_id.as_deref().or(self.synthetic_id.as_deref())?;
        let ArgumentState::Complete(arguments) = &self.arguments else {
            return None;
        };
        let call = ToolCall {
            id: id.to_owned(),
            name: self.name.clone()?,
            arguments: arguments.clone(),
        };
        self.is_complete = true;
        Some(call)
    }

    /// At the end of a response, a call without an ID or a name can neither run nor be left out
    /// while the other calls run.
    pub(super) fn ensure_identified(&self) -> anyhow::Result<()> {
        if self.name.is_none() {
            return Err(invalid_call(format_args!("{} has no name", self.label())));
        }
        if self.call_id.is_none() && self.synthetic_id.is_none() {
            return Err(invalid_call(format_args!("{} has no ID", self.label())));
        }
        Ok(())
    }

    pub(super) fn label(&self) -> String {
        self.call_id
            .as_ref()
            .or(self.item_ids.first())
            .cloned()
            .unwrap_or_else(|| match self.position {
                Some(position) => format!("at position {position}"),
                None => "without an ID".to_owned(),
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
    /// The call that an event belongs to by its position or ID.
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

    /// The Responses call that a description without a shared position or ID belongs to: one of
    /// the two has no ID, and what they say agrees. An announcement always starts a call. A call
    /// with the same arguments comes first. Order never decides between calls that say different
    /// things: then the response fails before any of its calls runs. This also holds for a
    /// description without IDs and arguments, if it could finish one of them.
    fn find_call_by_content(
        &self,
        call: CallReference<'_>,
        name: Option<&str>,
        arguments: Option<&str>,
        stage: Stage,
    ) -> anyhow::Result<Option<usize>> {
        let has_id = call.item_id.is_some() || call.call_id.is_some();
        let candidates: Vec<usize> = (0..self.tool_calls.len())
            .filter(|&index| {
                let pending = &self.tool_calls[index];
                let is_open = if has_id {
                    pending.item_ids.is_empty() && pending.call_id.is_none()
                } else {
                    name.is_some()
                        && match stage {
                            Stage::Part => false,
                            Stage::Whole => !pending.item_saved,
                            Stage::Final => !pending.is_listed,
                        }
                };
                is_open
                    && pending.is_call
                    && pending.source == call.source
                    && (pending.position.is_none() || call.position.is_none())
                    && (pending.name.is_none() || name.is_none() || pending.name.as_deref() == name)
                    && arguments.is_none_or(|text| pending.agrees_with(text))
            })
            .collect();
        let evidence = |index: usize| self.tool_calls[index].argument_evidence();
        let described = arguments
            .filter(|text| !is_blank(text))
            .map(|text| parse_arguments_text(text).map_err(|_| text));
        // The call whose arguments the description repeats.
        if described.is_some()
            && let Some(&index) = candidates
                .iter()
                .find(|&&index| evidence(index) == described)
        {
            return Ok(Some(index));
        }
        // Calls that say the same cannot be told apart. A description without IDs or arguments
        // binds nothing to a call that is complete already, so it can repeat any of them. If it
        // could finish an open call instead, which call runs would depend on order. Equal
        // evidence is a tie only if nothing later can tell the calls apart: their arguments are
        // complete, or only the final output is left, which is matched by evidence first. Then
        // the description finishes an open call: repeating a complete one changes nothing.
        let is_open = |index: usize| !self.tool_calls[index].is_complete;
        let is_settled =
            |index: usize| matches!(self.tool_calls[index].arguments, ArgumentState::Complete(_));
        let binds = has_id || described.is_some() || candidates.iter().any(|&index| is_open(index));
        let is_tie = |rest: &[usize], first: usize| {
            rest.iter().all(|&index| evidence(index) == evidence(first))
                && (stage == Stage::Final || candidates.iter().all(|&index| is_settled(index)))
        };
        match candidates.as_slice() {
            [] => Ok(None),
            [first, rest @ ..] if rest.is_empty() || !binds || is_tie(rest, *first) => {
                let open = candidates.iter().copied().find(|&index| is_open(index));
                Ok(Some(open.unwrap_or(*first)))
            }
            _ => Err(invalid_call(format_args!(
                "{} fits several calls that order alone would decide between",
                call.label()
            ))),
        }
    }

    /// A Responses item of another type, such as a message or reasoning. It owns its position
    /// and its IDs, so it can neither finish a call nor stand in for one.
    fn claim_other_item(&mut self, item: CallReference<'_>, ids: Vec<&str>) -> anyhow::Result<()> {
        let shared = self.tool_calls.iter().find(|pending| {
            pending.source == ToolCallSource::Responses
                && ((item.position.is_some() && pending.position == item.position)
                    || ids.iter().any(|id| {
                        pending.call_id.as_deref() == Some(*id)
                            || pending.item_ids.iter().any(|known| known == id)
                    }))
        });
        if let Some(pending) = shared {
            return Err(invalid_call(format_args!(
                "{} shares its position or ID with an item that is no call",
                pending.label()
            )));
        }
        self.other_item_positions.extend(item.position);
        self.other_item_ids
            .extend(ids.into_iter().map(str::to_owned));
        Ok(())
    }

    /// Takes one description of a call: a chunk, an event or a whole item. Returns the call that it
    /// belongs to and whether it brought anything new. Complete Responses calls wait in the parser.
    pub(super) fn collect_tool_call(
        &mut self,
        value: &Value,
        source: ToolCallSource,
        position: Option<u64>,
        stage: Stage,
    ) -> anyhow::Result<(Option<usize>, bool)> {
        let text = |path: &str| sent(value, path).and_then(Value::as_str);
        let item_type = text("/type").unwrap_or_default();
        let is_chat = source == ToolCallSource::ChatCompletions;
        let is_arguments = item_type.starts_with("response.function_call_arguments.");
        // Some Chat servers repeat the ID as blank text in later chunks of a call.
        let is_repeat = is_chat
            && position.is_some()
            && self
                .tool_calls
                .iter()
                .any(|pending| pending.source == source && pending.position == position);
        let item_id = text("/item_id")
            .or_else(|| text("/id"))
            .filter(|id| !is_blank(id) || (is_chat && !is_repeat));
        let call_id = text("/call_id")
            .or_else(|| text("/function/call_id"))
            .filter(|id| !(is_repeat && is_blank(id)));
        // A blank name is a missing one: it can still arrive.
        let name = text("/name")
            .or_else(|| text("/function/name"))
            .filter(|name| !is_blank(name));
        let arguments = sent(value, "/arguments")
            .or_else(|| sent(value, "/function/arguments"))
            .map(arguments_as_text);
        let has_id = item_id.is_some() || call_id.is_some();
        // Some servers leave out the type of a call.
        let is_call = matches!(item_type, "function_call" | "function")
            || if is_chat {
                has_id || name.is_some() || arguments.as_ref().is_some_and(|text| !text.is_empty())
            } else {
                item_type.is_empty() && (call_id.is_some() || name.is_some() || arguments.is_some())
            };
        let reference = CallReference {
            source,
            position,
            item_id: item_id.filter(|id| !is_blank(id)),
            call_id,
        };
        if !is_chat {
            if !is_call && !is_arguments {
                if !item_type.is_empty() {
                    let ids = [reference.item_id, call_id];
                    let ids = ids.into_iter().flatten().filter(|id| !is_blank(id));
                    self.claim_other_item(reference, ids.collect())?;
                }
                return Ok((None, false));
            }
            let is_claimed = position.is_some_and(|at| self.other_item_positions.contains(&at))
                || [reference.item_id, call_id]
                    .into_iter()
                    .flatten()
                    .any(|id| self.other_item_ids.contains(id));
            if is_claimed {
                return Err(invalid_call(format_args!(
                    "{} shares its position or ID with an item that is no call",
                    reference.label()
                )));
            }
            if let Some(status) = text("/status")
                && is_call
                && stage != Stage::Part
                && status != "completed"
            {
                return Err(invalid_call(format_args!(
                    "{} ended with the status {status}",
                    reference.label()
                )));
            }
        }
        // Arguments always belong to a call, also if nothing else ever describes it.
        let declares_call = is_call || is_arguments;

        let mut found = self.find_call(reference)?;
        // One response uses one format. A call in both could run twice.
        if found.is_some_and(|index| self.tool_calls[index].is_legacy) {
            return Err(invalid_call(format_args!(
                "{} was sent in both the tool_calls and the function_call field",
                reference.label()
            )));
        }
        let can_name_call = is_call && stage != Stage::Part || is_arguments;
        if found.is_none() && !is_chat && can_name_call {
            found = self.find_call_by_content(reference, name, arguments.as_deref(), stage)?;
        }
        let mut progress = found.is_none();
        let index = match found {
            // A position that was no call cannot become one after the response was complete.
            Some(index)
                if self.saw_terminal_completion
                    && declares_call
                    && !self.tool_calls[index].is_call =>
            {
                return Err(invalid_call(format_args!(
                    "{} was declared after the response was complete",
                    reference.label()
                )));
            }
            Some(index) => index,
            None if !(has_id || declares_call || (is_chat && position.is_some())) => {
                return Ok((None, false));
            }
            None if self.saw_terminal_completion => {
                return Err(invalid_call(format_args!(
                    "{} was declared after the response was complete",
                    reference.label()
                )));
            }
            None => {
                self.tool_calls.push(PendingToolCall {
                    source,
                    ..PendingToolCall::default()
                });
                self.tool_calls.len() - 1
            }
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
        pending.is_call |= declares_call;
        // Chat calls are finished by their finish reason, Responses calls by their finished item.
        pending.has_item |= is_call && (is_chat || stage != Stage::Part);
        pending.is_listed |= stage == Stage::Final;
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
                && call_id.is_none()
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
            if let Some(delta) = text("/delta") {
                progress |= pending.add_arguments(delta, false)?;
            }
            return Ok((Some(index), progress));
        }
        let is_whole = stage != Stage::Part;
        if let Some(arguments) = arguments {
            progress |= pending.add_arguments(&arguments, is_whole)?;
        }
        if is_whole && declares_call {
            if is_chat {
                self.tool_calls[index].close_arguments();
            } else {
                self.tool_calls[index].complete_arguments()?;
            }
        }
        let pending = &mut self.tool_calls[index];
        // Chat calls are complete only when their response says so.
        let completed = if is_chat { None } else { pending.complete() };
        if let Some(call) = completed {
            progress = true;
            self.ready_tool_calls.push((call, false));
        }
        Ok((Some(index), progress))
    }

    /// The order of the calls that the final output completes, for the history and for running
    /// them. The final output is matched by evidence first and can change the order of its items,
    /// so neither decides. Streamed calls keep the order of the stream: by position, or else by
    /// when they were first seen. Calls that only the final output declares follow, in its order.
    /// Calls that completed before the final output came keep their places in front of these.
    /// Returns the places of the final output in the order in which their items are saved.
    pub(super) fn order_final_calls(
        &mut self,
        streamed: usize,
        completed_from: usize,
        indexes: &[Option<usize>],
    ) -> Vec<usize> {
        let tool_calls = &self.tool_calls;
        let mut calls: Vec<(usize, usize)> = indexes
            .iter()
            .enumerate()
            .filter_map(|(place, index)| Some((place, (*index)?)))
            .collect();
        calls.sort_by_key(|&(place, index)| match tool_calls[index].position {
            _ if index >= streamed => (true, 0, place),
            position => (false, position.unwrap_or(u64::MAX), index),
        });
        let mut completed = self.ready_tool_calls.split_off(completed_from);
        completed.sort_by_cached_key(|(call, _)| {
            calls.iter().position(|&(_, index)| {
                let pending = &tool_calls[index];
                let id = pending
                    .call_id
                    .as_deref()
                    .or(pending.synthetic_id.as_deref());
                id == Some(call.id.as_str())
            })
        });
        self.ready_tool_calls.extend(completed);
        let mut sorted = calls.into_iter().map(|(place, _)| place);
        (0..indexes.len())
            .map(|place| match indexes[place] {
                Some(_) => sorted.next().unwrap_or(place),
                None => place,
            })
            .collect()
    }

    /// The first finished item of a Responses call, for the history. It says what the call that
    /// runs says, also where the provider left something out or its arguments were repaired.
    pub(super) fn finished_call_item(&mut self, index: usize, item: &Value) -> Option<Value> {
        let pending = &mut self.tool_calls[index];
        if !pending.is_complete || std::mem::replace(&mut pending.item_saved, true) {
            return None;
        }
        let mut item = item.clone();
        item["call_id"] = pending.call_id.as_deref().into();
        item["name"] = pending.name.as_deref().into();
        let text = item["arguments"].as_str().unwrap_or_default();
        let ArgumentState::Complete(arguments) = &pending.arguments else {
            return None;
        };
        item["arguments"] = arguments_for_history(text, arguments).into();
        Some(item)
    }

    /// A completed response has finished every call and every argument event that it declared.
    pub(super) fn ensure_calls_finished(&self) -> anyhow::Result<()> {
        for pending in &self.tool_calls {
            // A Chat response that was cut off or filtered runs none of its calls.
            let is_cut = pending.source == ToolCallSource::ChatCompletions && self.is_cut;
            if pending.is_call && !pending.is_complete && !is_cut {
                pending.ensure_identified()?;
                return Err(invalid_call(format_args!(
                    "{} was never finished",
                    pending.label()
                )));
            }
        }
        Ok(())
    }
}

/// The provider's own text if it says exactly what runs, or else the arguments that run.
pub(crate) fn arguments_for_history(text: &str, arguments: &Value) -> String {
    match serde_json::from_str::<Value>(text) {
        Ok(said) if said == *arguments => text.to_owned(),
        _ => arguments_as_text(arguments),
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
