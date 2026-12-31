use super::*;
use serde_json::Value;

impl StreamParser {
    pub(super) fn reasoning_summary_delta_from_event<'a>(
        &self,
        value: &'a Value,
        item_type: &str,
    ) -> Option<(&'a str, bool)> {
        if item_type == "response.reasoning_summary_text.delta"
            && let Some(text) = value.get("delta").and_then(Value::as_str)
        {
            return Some((text, true));
        }
        value
            .pointer("/choices/0/delta/reasoning_content")
            .or_else(|| value.pointer("/choices/0/message/reasoning_content"))
            .and_then(Value::as_str)
            .map(|text| (text, false))
    }

    pub(super) fn reasoning_summary_done_from_event<'a>(
        &self,
        value: &'a Value,
        item_type: &str,
    ) -> Option<(&'a str, Option<&'a str>)> {
        if item_type != "response.reasoning_summary_text.done" {
            return None;
        }
        let summary = value.pointer("/text").and_then(Value::as_str)?;
        let item_id = value
            .pointer("/item/id")
            .and_then(Value::as_str)
            .or_else(|| value.get("item_id").and_then(Value::as_str))
            .or_else(|| value.get("id").and_then(Value::as_str));
        Some((summary, item_id))
    }

    pub(super) fn reconcile_reasoning_summary_complete(
        &mut self,
        summary: &str,
        item_id: Option<&str>,
    ) -> Vec<ProviderEvent> {
        if summary.trim().is_empty() {
            return Vec::new();
        }
        let key = item_id
            .filter(|id| !id.trim().is_empty())
            .map(|id| format!("id:{id}"))
            .unwrap_or_else(|| "legacy".to_string());
        if item_id.is_some() {
            self.saw_identified_reasoning_completion = true;
        }
        if self
            .completed_reasoning_summary_keys
            .get(&key)
            .is_some_and(|previous| previous == summary)
        {
            return Vec::new();
        }
        self.completed_reasoning_summary_keys
            .insert(key, summary.to_string());

        let mut events = Vec::new();
        if item_id.is_none() {
            self.completed_reasoning_summary_text = Some(summary.to_string());
            if let Some(suffix) = summary.strip_prefix(&self.reasoning_summary_text) {
                if !suffix.is_empty() {
                    self.reasoning_summary_text.push_str(suffix);
                    events.push(ProviderEvent::ReasoningSummaryDelta(suffix.to_string()));
                }
            } else {
                self.reasoning_summary_text.clear();
                self.reasoning_summary_text.push_str(summary);
            }
        }

        events.push(ProviderEvent::ReasoningSummaryCompleteIdentified(
            ReasoningSummary {
                text: summary.to_string(),
                item_id: item_id.map(ToString::to_string),
                turn_id: None,
                provider_summary: true,
            },
        ));
        events
    }

    // qwen/vLLM embeds reasoning as inline text ending with </think> (no opening <think> tag).
    // Buffer chat content until </think> or terminal flush: there is no safe threshold to
    // distinguish reasoning from normal text without the closing marker. Reasoning length is
    // unbounded (verified >6KB in live capture), so any byte threshold either breaks long
    // reasoning or adds latency. Non-thinking models accept buffering until stream end.
    pub(super) fn process_chat_content_delta(
        &mut self,
        delta: &str,
    ) -> (Option<String>, Option<String>) {
        // Text after the end of the response waits for the end, so that a call in it fails the
        // response.
        if self.content_after_completion && self.gemma_inline_tool_calls_enabled {
            self.content_buffer.push_str(delta);
            return (None, None);
        }
        if self.thinking_complete {
            return (None, (!delta.is_empty()).then(|| delta.to_string()));
        }

        const CLOSE_MARKER: &str = "</think>";
        self.content_buffer.push_str(delta);

        if let Some(relative_index) =
            self.content_buffer[self.content_search_start..].find(CLOSE_MARKER)
        {
            let close_index = self.content_search_start + relative_index;
            let reasoning = self.content_buffer[..close_index].to_string();
            let visible_start = close_index + CLOSE_MARKER.len();
            let visible = self.content_buffer[visible_start..].to_string();
            self.content_buffer.clear();
            self.content_search_start = 0;
            self.thinking_complete = true;
            return (
                (!reasoning.is_empty()).then_some(reasoning),
                (!visible.is_empty()).then_some(visible),
            );
        }

        self.content_search_start = self
            .content_buffer
            .len()
            .saturating_sub(CLOSE_MARKER.len().saturating_sub(1));
        while !self
            .content_buffer
            .is_char_boundary(self.content_search_start)
        {
            self.content_search_start -= 1;
        }

        (None, None)
    }

    pub(super) fn flush_pending_chat_content(
        &mut self,
        events: &mut Vec<ProviderEvent>,
    ) -> anyhow::Result<()> {
        if self.content_buffer.is_empty() {
            return Ok(());
        }
        self.content_search_start = 0;
        let text = std::mem::take(&mut self.content_buffer);
        // ponytail: if </think> never arrived, treat buffered content as visible text.
        self.thinking_complete = true;

        // Gemma 4 / vLLM diffusion models sometimes emit tool calls inline in content
        // using the Hermes-style format: <|tool_call>call:NAME{ARGS}<tool_call|>
        // where <|"|> is an escaped double quote. Parse these before emitting as text.
        if self.gemma_inline_tool_calls_enabled
            && let Some(tool_calls) = self.parse_gemma_inline_tool_calls(&text)
        {
            if self.content_after_completion {
                return Err(invalid_call(format_args!(
                    "in the text was sent after the response was complete"
                )));
            }
            self.has_inline_calls = true;
            self.ensure_one_call_format()?;
            // They wait for the end of the response like every other call.
            self.ready_tool_calls
                .extend(tool_calls.into_iter().map(|call| (call, true)));
        } else {
            self.emitted_text_delta = true;
            events.push(ProviderEvent::TextDelta(text));
        }
        Ok(())
    }
}

pub(super) fn reasoning_summary_text(item: &Value) -> Option<String> {
    if item.get("type").and_then(Value::as_str) != Some("reasoning") {
        return None;
    }
    let parts = item
        .get("summary")
        .and_then(Value::as_array)?
        .iter()
        .filter(|part| part.get("type").and_then(Value::as_str) == Some("summary_text"))
        .filter_map(|part| part.get("text").and_then(Value::as_str))
        .filter(|text| !text.trim().is_empty())
        .map(ToString::to_string)
        .collect::<Vec<_>>();
    (!parts.is_empty()).then(|| parts.join("\n"))
}
