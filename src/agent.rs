use crate::{
    context::{
        compact_session, estimate_messages_tokens, estimate_text_tokens, session_context_block,
        usage_input_tokens, ContextBudget, ContextCache, ContextCacheEntry,
    },
    instructions::{InstructionFile, InstructionSourceKind},
    output::{
        tool_display_summary, ActivityEvent, ActivityId, ActivityKind, ActivityMetadata,
        ActivitySender, ActivityStatus, OutputEvent, ToolDispatchContext,
    },
    providers::{
        ChatMessage, Provider, ProviderEvent, ProviderRequest, ProviderToolResult, ToolCall, Usage,
    },
    sessions::{try_record_session_event, Session},
    skills::SkillDiscovery,
    tool_display::format_tool_block,
    tools::{ToolResult, ToolRuntime},
};
use serde_json::json;
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

#[allow(dead_code)]
pub type AssistantTextSink<'a> = dyn FnMut(&str) -> anyhow::Result<()> + 'a;

pub trait AgentOutputSink {
    fn assistant_delta(&mut self, text: &str) -> anyhow::Result<()>;
    fn activity_event(&mut self, _event: ActivityEvent) -> anyhow::Result<()> {
        Ok(())
    }
    fn activity_sender(&self) -> Option<ActivitySender> {
        None
    }
    fn current_parent_activity_id(&self) -> Option<ActivityId> {
        None
    }
    fn tool_result(&mut self, call: &ToolCall, result: &ToolResult) -> anyhow::Result<()> {
        let block = format_tool_block(call, result);
        self.tool_block(&block)
    }
    fn output_event(&mut self, event: OutputEvent) -> anyhow::Result<()> {
        match event {
            OutputEvent::AssistantDelta { text } => self.assistant_delta(&text),
            OutputEvent::ToolResult { call, result, .. } => self.tool_result(&call, &result),
            OutputEvent::SessionHeader { .. }
            | OutputEvent::UserPrompt { .. }
            | OutputEvent::ContextUsage { .. }
            | OutputEvent::AssistantComplete { .. } => Ok(()),
        }
    }
    fn tool_block(&mut self, block: &str) -> anyhow::Result<()>;
}

#[allow(dead_code)]
struct AssistantOnlySink<'a> {
    on_text_delta: &'a mut AssistantTextSink<'a>,
}

impl AgentOutputSink for AssistantOnlySink<'_> {
    fn assistant_delta(&mut self, text: &str) -> anyhow::Result<()> {
        (self.on_text_delta)(text)
    }

    fn tool_block(&mut self, _block: &str) -> anyhow::Result<()> {
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentSession {
    provider_id: String,
    model: String,
    system_prompt: String,
    context_budget: ContextBudget,
    context_cache_dir: Option<PathBuf>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct AgentRunOutput {
    pub text: String,
    pub usage: Option<Usage>,
    pub tool_results: Vec<ToolResult>,
}

impl AgentSession {
    pub fn new(
        model: impl Into<String>,
        instructions: &[InstructionFile],
        skills: &SkillDiscovery,
    ) -> Self {
        let model = normalize_agent_identifier(model.into(), "model");
        Self {
            provider_id: crate::providers::OPENAI_CODEX_PROVIDER.to_string(),
            model,
            system_prompt: build_system_prompt(instructions, skills),
            context_budget: ContextBudget::default(),
            context_cache_dir: None,
        }
    }

    pub fn with_provider_id(mut self, provider_id: impl Into<String>) -> Self {
        self.provider_id = normalize_agent_identifier(provider_id.into(), "provider");
        self
    }

    pub fn with_extra_context(mut self, extra_context: String) -> Self {
        if !extra_context.trim().is_empty() {
            self.system_prompt
                .push_str("\nNext prompt extra context:\n");
            self.system_prompt.push_str(&extra_context);
            self.system_prompt.push('\n');
        }
        self
    }

    pub fn with_context_budget(mut self, budget: ContextBudget) -> Self {
        self.context_budget = budget;
        self
    }

    pub fn with_context_cache_dir(mut self, cache_dir: PathBuf) -> Self {
        self.context_cache_dir = Some(cache_dir);
        self
    }

    // Compatibility wrapper used by external/simple callers; structured CLI uses output sinks.
    #[allow(dead_code)]
    pub fn run_print_with_tools<P: Provider + ?Sized>(
        &self,
        provider: &P,
        prompt: &str,
        tools: Option<&ToolRuntime>,
        session: Option<&Session>,
        cwd: &Path,
    ) -> anyhow::Result<AgentRunOutput> {
        self.run_print_with_tools_streaming(provider, prompt, tools, session, cwd, None)
    }

    // Compatibility wrapper for text-delta callbacks.
    #[allow(dead_code)]
    pub fn run_print_with_tools_streaming<P: Provider + ?Sized>(
        &self,
        provider: &P,
        prompt: &str,
        tools: Option<&ToolRuntime>,
        session: Option<&Session>,
        cwd: &Path,
        on_text_delta: Option<&mut AssistantTextSink<'_>>,
    ) -> anyhow::Result<AgentRunOutput> {
        match on_text_delta {
            Some(sink) => {
                let mut sink = AssistantOnlySink {
                    on_text_delta: sink,
                };
                self.run_print_with_tools_streaming_output(
                    provider,
                    prompt,
                    tools,
                    session,
                    cwd,
                    Some(&mut sink),
                )
            }
            None => self
                .run_print_with_tools_streaming_output(provider, prompt, tools, session, cwd, None),
        }
    }

    pub fn run_print_with_tools_streaming_output<P: Provider + ?Sized>(
        &self,
        provider: &P,
        prompt: &str,
        tools: Option<&ToolRuntime>,
        session: Option<&Session>,
        cwd: &Path,
        mut output_sink: Option<&mut dyn AgentOutputSink>,
    ) -> anyhow::Result<AgentRunOutput> {
        let mut messages = self.build_messages(prompt, session)?;
        self.ensure_context_fits(&mut messages, session, cwd)?;
        self.record_context_cache(&messages, session, cwd);
        try_record_session_event(session, cwd, "user_input", json!({"text": prompt}));
        if let Some(sink) = output_sink.as_deref_mut() {
            sink.output_event(OutputEvent::UserPrompt {
                text: prompt.to_string(),
            })?;
        }

        let mut output = AgentRunOutput::default();
        let mut current_assistant_segment = String::new();
        // Performance-sensitive: batch assistant_chunk persistence; only replace with proven faster behavior-preserving code.
        let mut assistant_chunk_batch = AssistantChunkBatch::new(session, cwd);
        let mut conversation_items = Vec::new();
        let mut continuation_results = Vec::new();
        let mut seen_tool_calls = HashSet::new();
        let mut iteration = 0;
        loop {
            let request = ProviderRequest::new(self.model.clone(), messages.clone())
                .with_response_items(conversation_items.clone())
                .with_tool_results(continuation_results.clone());
            if let Some(sink) = output_sink.as_deref_mut() {
                sink.output_event(OutputEvent::ContextUsage {
                    current_tokens: estimate_provider_request_input_tokens(&request),
                    max_tokens: self.context_budget.max_tokens,
                })?;
            }
            let mut tool_calls = Vec::new();
            let mut turn_response_items = Vec::new();
            let mut sink_error = None;
            let stream_result = provider.stream(request, &mut |event| {
                if sink_error.is_some() {
                    return;
                }
                match event {
                    ProviderEvent::TextDelta(delta) => {
                        output.text.push_str(&delta);
                        current_assistant_segment.push_str(&delta);
                        assistant_chunk_batch.push(&delta);
                        if let Some(sink) = output_sink.as_deref_mut() {
                            if let Err(error) = sink.output_event(OutputEvent::AssistantDelta {
                                text: delta.clone(),
                            }) {
                                assistant_chunk_batch.flush();
                                sink_error = Some(error);
                            }
                        }
                        assistant_chunk_batch.flush_if_full();
                    }
                    ProviderEvent::Usage(usage) => {
                        if let Some(sink) = output_sink.as_deref_mut() {
                            if let Err(error) = sink.output_event(OutputEvent::ContextUsage {
                                current_tokens: usage_input_tokens(&usage),
                                max_tokens: self.context_budget.max_tokens,
                            }) {
                                assistant_chunk_batch.flush();
                                sink_error = Some(error);
                                return;
                            }
                        }
                        output.usage = Some(usage);
                    }
                    ProviderEvent::ToolCall(call) => {
                        // Intentional ordering: flush text before tool processing; do not simplify unless equally ordered and faster.
                        assistant_chunk_batch.flush();
                        tool_calls.push(call);
                    }
                    ProviderEvent::ResponseItem(item) => turn_response_items.push(item),
                    ProviderEvent::Done => {}
                }
            });
            if let Some(error) = sink_error {
                assistant_chunk_batch.flush();
                return Err(error);
            }
            if let Err(error) = stream_result {
                assistant_chunk_batch.flush();
                return Err(error);
            }

            conversation_items.extend(turn_response_items);

            if tool_calls.is_empty() {
                assistant_chunk_batch.flush();
                if let Some(sink) = output_sink.as_deref_mut() {
                    sink.output_event(OutputEvent::AssistantComplete {
                        text: current_assistant_segment.clone(),
                    })?;
                }
                try_record_session_event(
                    session,
                    cwd,
                    "assistant_output",
                    json!({"text": output.text, "usage": output.usage}),
                );
                break;
            }

            if !current_assistant_segment.is_empty() {
                assistant_chunk_batch.flush();
                if let Some(sink) = output_sink.as_deref_mut() {
                    sink.output_event(OutputEvent::AssistantComplete {
                        text: current_assistant_segment.clone(),
                    })?;
                }
            }

            continuation_results = Vec::new();
            for (tool_index, call) in tool_calls.into_iter().enumerate() {
                if !seen_tool_calls.insert(ToolCallFingerprint::from(&call)) {
                    anyhow::bail!("duplicate tool call suppressed");
                }
                append_tool_call_event(session, cwd, &call);
                if !has_function_call_item(&conversation_items, &call.id) {
                    conversation_items.push(function_call_item(&call));
                }
                let activity_id = activity_id_for_call(iteration, tool_index, &call);
                let mut display_call = call.clone();
                if display_call.id.trim().is_empty() {
                    display_call.id = activity_id.as_str().to_string();
                }
                let parent_activity_id = output_sink
                    .as_deref()
                    .and_then(AgentOutputSink::current_parent_activity_id);
                let activity_sender = output_sink
                    .as_deref()
                    .and_then(AgentOutputSink::activity_sender);
                let metadata = tool_activity_metadata(&call, None);
                if let Some(sink) = output_sink.as_deref_mut() {
                    sink.activity_event(ActivityEvent::Started {
                        id: activity_id.clone(),
                        parent_id: parent_activity_id.clone(),
                        kind: ActivityKind::Tool,
                        status: ActivityStatus::Running,
                        metadata,
                    })?;
                }
                let dispatch_context =
                    ToolDispatchContext::new(Some(activity_id.clone()), activity_sender.clone());
                let (provider_result, tool_result) =
                    execute_tool_call(tools, session, cwd, call.clone(), dispatch_context);
                let summary = tool_display_summary(&call, &tool_result);
                if let Some(sink) = output_sink.as_deref_mut() {
                    sink.activity_event(ActivityEvent::Finished {
                        id: activity_id,
                        status: if tool_result.success {
                            ActivityStatus::Success
                        } else {
                            ActivityStatus::Failed
                        },
                        metadata: Some(tool_activity_metadata(&call, Some(&tool_result))),
                    })?;
                }
                conversation_items.push(function_call_output_item(&provider_result));
                output.tool_results.push(tool_result.clone());
                if let Some(sink) = output_sink.as_deref_mut() {
                    sink.output_event(OutputEvent::ToolResult {
                        summary: Box::new(summary),
                        call: Box::new(display_call),
                        result: Box::new(tool_result.clone()),
                    })?;
                }
                continuation_results.push(provider_result);
            }
            current_assistant_segment.clear();
            iteration += 1;
        }
        Ok(output)
    }

    fn build_messages(
        &self,
        prompt: &str,
        session: Option<&Session>,
    ) -> anyhow::Result<Vec<ChatMessage>> {
        let mut system = self.system_prompt.clone();
        let context_block = session_context_block(session, &self.context_budget)?;
        if !context_block.trim().is_empty() {
            system.push_str("\nSession context for continuity:\n");
            system.push_str(&context_block);
        }
        Ok(vec![
            ChatMessage::system(system),
            ChatMessage::user(prompt.to_string()),
        ])
    }

    fn ensure_context_fits(
        &self,
        messages: &mut Vec<ChatMessage>,
        session: Option<&Session>,
        cwd: &Path,
    ) -> anyhow::Result<()> {
        if !self.context_budget.enabled {
            return Ok(());
        }
        let initial_tokens = estimate_messages_tokens(messages);
        if initial_tokens <= self.context_budget.threshold_tokens() {
            return Ok(());
        }
        let Some(session) = session else {
            anyhow::bail!(
                "estimated context {initial_tokens} tokens exceeds threshold {} and no session is available to compact",
                self.context_budget.threshold_tokens()
            );
        };
        let before = initial_tokens;
        let _summary = compact_session(session, cwd, &self.context_budget)?;
        *messages = self.build_messages(
            messages
                .last()
                .map(|m| m.content.as_str())
                .unwrap_or_default(),
            Some(session),
        )?;
        let after = estimate_messages_tokens(messages);
        if after >= before || after > self.context_budget.threshold_tokens() {
            anyhow::bail!(
                "context compaction failed to reduce context below threshold: before={before}, after={after}, threshold={}",
                self.context_budget.threshold_tokens()
            );
        }
        try_record_session_event(
            Some(session),
            cwd,
            "context_cache",
            json!({"status":"auto_compacted", "tokens_before": before, "tokens_after": after}),
        );
        Ok(())
    }

    fn record_context_cache(
        &self,
        messages: &[ChatMessage],
        session: Option<&Session>,
        cwd: &Path,
    ) {
        let Some(cache_dir) = &self.context_cache_dir else {
            return;
        };
        let cache = ContextCache::new(cache_dir.clone());
        let key = ContextCache::key(
            &self.provider_id,
            &self.model,
            &self.system_prompt,
            messages,
            &[],
        );
        let token_estimate = estimate_messages_tokens(messages);
        let (status, error) = match cache.read(&key) {
            Ok(Some(_)) => ("hit", None),
            Ok(None) => match cache.write(&ContextCacheEntry {
                key: key.clone(),
                token_estimate,
                messages: messages.to_vec(),
            }) {
                Ok(()) => ("miss_write", None),
                Err(error) => ("write_error", Some(safe_error_message(&error))),
            },
            Err(error) => ("read_error", Some(safe_error_message(&error))),
        };
        let mut payload = json!({"status": status, "key": key, "token_estimate": token_estimate});
        if let Some(error) = error {
            payload["error"] = json!(error);
        }
        try_record_session_event(session, cwd, "context_cache", payload);
    }
}

#[derive(Debug, Clone, Hash, PartialEq, Eq)]
struct ToolCallFingerprint {
    id: String,
    name: String,
    arguments: String,
}

impl From<&ToolCall> for ToolCallFingerprint {
    fn from(call: &ToolCall) -> Self {
        Self {
            id: call.id.clone(),
            name: call.name.clone(),
            arguments: call.arguments.to_string(),
        }
    }
}

fn normalize_agent_identifier(value: String, fallback: &str) -> String {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        fallback.to_string()
    } else {
        trimmed.to_string()
    }
}

fn safe_error_message(error: &anyhow::Error) -> String {
    error
        .chain()
        .next()
        .map(ToString::to_string)
        .unwrap_or_else(|| "unknown error".to_string())
}

fn has_function_call_item(items: &[serde_json::Value], call_id: &str) -> bool {
    items.iter().any(|item| {
        item.get("type").and_then(serde_json::Value::as_str) == Some("function_call")
            && item.get("call_id").and_then(serde_json::Value::as_str) == Some(call_id)
    })
}

fn function_call_item(call: &ToolCall) -> serde_json::Value {
    json!({
        "type": "function_call",
        "call_id": call.id.clone(),
        "name": call.name.clone(),
        "arguments": arguments_json_text(&call.arguments),
        "status": "completed",
    })
}

fn function_call_output_item(result: &ProviderToolResult) -> serde_json::Value {
    json!({
        "type": "function_call_output",
        "call_id": result.call_id.clone(),
        "output": result.output.clone(),
    })
}

fn arguments_json_text(arguments: &serde_json::Value) -> String {
    match arguments {
        serde_json::Value::String(text) => text.clone(),
        value => value.to_string(),
    }
}

fn activity_id_for_call(iteration: usize, tool_index: usize, call: &ToolCall) -> ActivityId {
    if call.id.trim().is_empty() {
        ActivityId::new(format!("turn-{iteration}/tool-{tool_index}-{}", call.name))
    } else {
        ActivityId::new(call.id.clone())
    }
}

fn tool_activity_metadata(call: &ToolCall, result: Option<&ToolResult>) -> ActivityMetadata {
    let summary = result.map(|result| tool_display_summary(call, result));
    let mut metadata = ActivityMetadata::new(
        summary
            .as_ref()
            .map(|summary| summary.label.clone())
            .unwrap_or_else(|| call.name.clone()),
    );
    if let Some(summary) = summary {
        metadata.fields = summary.metadata;
    }
    metadata
}

fn estimate_provider_request_input_tokens(request: &ProviderRequest) -> usize {
    let message_tokens = estimate_messages_tokens(&request.messages);
    let response_item_tokens: usize = request
        .response_items
        .iter()
        .map(|item| estimate_text_tokens(&item.to_string()) + 4)
        .sum();
    let tool_result_tokens: usize = request
        .tool_results
        .iter()
        .map(|result| {
            estimate_text_tokens(&result.call_id)
                + estimate_text_tokens(&result.tool_name)
                + estimate_text_tokens(&result.output)
                + 4
        })
        .sum();
    message_tokens
        .saturating_add(response_item_tokens)
        .saturating_add(tool_result_tokens)
}

fn execute_tool_call(
    tools: Option<&ToolRuntime>,
    session: Option<&Session>,
    cwd: &Path,
    call: ToolCall,
    context: ToolDispatchContext,
) -> (ProviderToolResult, ToolResult) {
    let result = tools.map_or_else(
        || ToolResult {
            tool_name: call.name.clone(),
            success: false,
            content: "tool runtime is not configured".to_string(),
            metadata: json!({"call_id": call.id.clone()}),
        },
        |tools| tools.dispatch_with_context(&call.name, call.arguments, context),
    );
    try_record_session_event(
        session,
        cwd,
        "tool_result",
        json!({"call_id": call.id.clone(), "result": result.clone()}),
    );
    let provider_result = ProviderToolResult {
        call_id: call.id,
        tool_name: result.tool_name.clone(),
        success: result.success,
        output: result.content.clone(),
    };
    (provider_result, result)
}

fn append_tool_call_event(session: Option<&Session>, cwd: &Path, call: &ToolCall) {
    try_record_session_event(
        session,
        cwd,
        "tool_call",
        json!({"id": call.id.clone(), "name": call.name.clone(), "arguments": call.arguments.clone()}),
    );
}

pub const ASSISTANT_CHUNK_BATCH_BYTES: usize = 4 * 1024;

struct AssistantChunkBatch<'a> {
    session: Option<&'a Session>,
    cwd: &'a Path,
    text: String,
}

impl<'a> AssistantChunkBatch<'a> {
    fn new(session: Option<&'a Session>, cwd: &'a Path) -> Self {
        Self {
            session,
            cwd,
            text: String::new(),
        }
    }

    fn push(&mut self, delta: &str) {
        self.text.push_str(delta);
    }

    fn flush_if_full(&mut self) {
        if self.text.len() >= ASSISTANT_CHUNK_BATCH_BYTES {
            self.flush();
        }
    }

    fn flush(&mut self) {
        if self.text.is_empty() {
            return;
        }
        let text = std::mem::take(&mut self.text);
        try_record_session_event(
            self.session,
            self.cwd,
            "assistant_chunk",
            json!({"text": text}),
        );
    }
}

fn build_system_prompt(instructions: &[InstructionFile], skills: &SkillDiscovery) -> String {
    let mut prompt = String::from(concat!(
        "You are magi-code, a local CLI coding agent. ",
        "Follow repository instructions, keep changes scoped, ",
        "and use only the built-in cwd-scoped tools when needed.\n\n"
    ));
    if instructions.is_empty() {
        prompt.push_str("No AGENTS.md instruction files were discovered.\n");
    } else {
        prompt.push_str("Discovered instruction files, in precedence order:\n");
        for instruction in instructions {
            let label = match instruction.kind {
                InstructionSourceKind::User => "user",
                InstructionSourceKind::Repository => "repository",
            };
            prompt.push_str(&format!(
                "\n--- {label}: {} ---\n{}\n",
                instruction.path.display(),
                instruction.content
            ));
        }
    }

    prompt.push_str("\nAvailable skills for future slash-command loading:\n");
    if skills.skills.is_empty() {
        prompt.push_str("- none\n");
    } else {
        for name in skills.skills.keys() {
            prompt.push_str(&format!("- {name}\n"));
        }
    }
    prompt.push_str(
        "\nAvailable built-in tools: read, bash, edit, write, ffgrep, parallel_subagents.\n",
    );
    prompt
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{sessions::SessionEvent, skills::Skill};
    use serde_json::{json, Value};
    use std::{
        collections::BTreeMap,
        path::PathBuf,
        sync::{Arc, Mutex},
    };

    #[derive(Default)]
    struct CapturingOutputSink {
        text: String,
        blocks: Vec<String>,
        outputs: Vec<OutputEvent>,
        activities: Vec<ActivityEvent>,
    }

    impl AgentOutputSink for CapturingOutputSink {
        fn assistant_delta(&mut self, text: &str) -> anyhow::Result<()> {
            self.text.push_str(text);
            Ok(())
        }

        fn output_event(&mut self, event: OutputEvent) -> anyhow::Result<()> {
            match &event {
                OutputEvent::AssistantDelta { text } => self.text.push_str(text),
                OutputEvent::AssistantComplete { .. } | OutputEvent::ContextUsage { .. } => {}
                OutputEvent::ToolResult { call, result, .. } => {
                    self.blocks.push(format_tool_block(call, result));
                }
                OutputEvent::SessionHeader { .. } | OutputEvent::UserPrompt { .. } => {}
            }
            self.outputs.push(event);
            Ok(())
        }

        fn activity_event(&mut self, event: ActivityEvent) -> anyhow::Result<()> {
            self.activities.push(event);
            Ok(())
        }

        fn tool_block(&mut self, block: &str) -> anyhow::Result<()> {
            self.blocks.push(block.to_string());
            Ok(())
        }
    }

    #[derive(Clone, Copy)]
    enum SinkFailurePoint {
        ActivityStarted,
        ActivityFinished,
        ToolResult,
    }

    struct FailingOutputSink {
        failure_point: SinkFailurePoint,
        activities: Vec<ActivityEvent>,
        outputs: Vec<OutputEvent>,
    }

    impl FailingOutputSink {
        fn new(failure_point: SinkFailurePoint) -> Self {
            Self {
                failure_point,
                activities: Vec::new(),
                outputs: Vec::new(),
            }
        }
    }

    impl AgentOutputSink for FailingOutputSink {
        fn assistant_delta(&mut self, _text: &str) -> anyhow::Result<()> {
            Ok(())
        }

        fn output_event(&mut self, event: OutputEvent) -> anyhow::Result<()> {
            if matches!(
                (&self.failure_point, &event),
                (SinkFailurePoint::ToolResult, OutputEvent::ToolResult { .. })
            ) {
                anyhow::bail!("sink tool result broke");
            }
            self.outputs.push(event);
            Ok(())
        }

        fn activity_event(&mut self, event: ActivityEvent) -> anyhow::Result<()> {
            if matches!(
                (&self.failure_point, &event),
                (
                    SinkFailurePoint::ActivityStarted,
                    ActivityEvent::Started { .. }
                ) | (
                    SinkFailurePoint::ActivityFinished,
                    ActivityEvent::Finished { .. }
                )
            ) {
                anyhow::bail!("sink activity broke");
            }
            self.activities.push(event);
            Ok(())
        }

        fn tool_block(&mut self, _block: &str) -> anyhow::Result<()> {
            Ok(())
        }
    }

    struct ScriptedProvider {
        responses: Mutex<Vec<Vec<ProviderEvent>>>,
        requests: Mutex<Vec<ProviderRequest>>,
    }

    impl ScriptedProvider {
        fn new(responses: Vec<Vec<ProviderEvent>>) -> Self {
            Self {
                responses: Mutex::new(responses.into_iter().rev().collect()),
                requests: Mutex::new(Vec::new()),
            }
        }

        fn requests(&self) -> Vec<ProviderRequest> {
            self.requests.lock().unwrap().clone()
        }
    }

    impl Provider for ScriptedProvider {
        fn stream(
            &self,
            request: ProviderRequest,
            on_event: &mut dyn FnMut(ProviderEvent),
        ) -> anyhow::Result<()> {
            self.requests.lock().unwrap().push(request);
            let events = self.responses.lock().unwrap().pop().unwrap_or_default();
            for event in events {
                on_event(event);
            }
            Ok(())
        }
    }

    struct FailingProvider {
        events: Vec<ProviderEvent>,
    }

    impl Provider for FailingProvider {
        fn stream(
            &self,
            _request: ProviderRequest,
            on_event: &mut dyn FnMut(ProviderEvent),
        ) -> anyhow::Result<()> {
            for event in self.events.clone() {
                on_event(event);
            }
            anyhow::bail!("provider broke")
        }
    }

    fn assistant_chunk_text(events: &[SessionEvent]) -> String {
        events
            .iter()
            .filter(|event| event.event_type == "assistant_chunk")
            .filter_map(|event| event.payload["text"].as_str())
            .collect::<String>()
    }

    fn read_call(id: &str) -> ProviderEvent {
        ProviderEvent::ToolCall(ToolCall {
            id: id.to_string(),
            name: "read".to_string(),
            arguments: json!({"path":"file.txt"}),
        })
    }

    #[test]
    fn text_only_run_does_not_continue() {
        let provider = ScriptedProvider::new(vec![vec![
            ProviderEvent::TextDelta("hello".to_string()),
            ProviderEvent::Done,
        ]]);
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default());

        let output = agent
            .run_print_with_tools(&provider, "say hi", None, None, Path::new("."))
            .unwrap();

        assert_eq!(output.text, "hello");
        assert_eq!(provider.requests().len(), 1);
    }

    #[test]
    fn text_only_run_streams_deltas_and_preserves_output() {
        let provider = ScriptedProvider::new(vec![vec![
            ProviderEvent::TextDelta("hel".to_string()),
            ProviderEvent::TextDelta("lo".to_string()),
            ProviderEvent::Done,
        ]]);
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
        let mut streamed = Vec::new();
        let mut sink = |delta: &str| {
            streamed.push(delta.to_string());
            Ok(())
        };

        let output = agent
            .run_print_with_tools_streaming(
                &provider,
                "say hi",
                None,
                None,
                Path::new("."),
                Some(&mut sink),
            )
            .unwrap();

        assert_eq!(streamed, vec!["hel", "lo"]);
        assert_eq!(output.text, "hello");
        assert_eq!(provider.requests().len(), 1);
    }

    #[test]
    fn assistant_delta_reaches_sink_before_best_effort_session_chunk_recording() {
        let temp = tempfile::TempDir::new().unwrap();
        let provider = ScriptedProvider::new(vec![vec![
            ProviderEvent::TextDelta("hello".to_string()),
            ProviderEvent::Done,
        ]]);
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
        let mut event_types_seen_by_sink = Vec::new();
        let mut sink = |delta: &str| {
            assert_eq!(delta, "hello");
            event_types_seen_by_sink = session
                .read_events()
                .unwrap()
                .into_iter()
                .map(|event| event.event_type)
                .collect::<Vec<_>>();
            Ok(())
        };

        let output = agent
            .run_print_with_tools_streaming(
                &provider,
                "say hi",
                None,
                Some(&session),
                temp.path(),
                Some(&mut sink),
            )
            .unwrap();

        assert_eq!(output.text, "hello");
        assert_eq!(event_types_seen_by_sink, vec!["user_input"]);
        let final_event_types = session
            .read_events()
            .unwrap()
            .into_iter()
            .map(|event| event.event_type)
            .collect::<Vec<_>>();
        assert_eq!(
            final_event_types,
            vec!["user_input", "assistant_chunk", "assistant_output"]
        );
    }

    #[test]
    fn streaming_sink_error_returns_after_provider_callback_without_final_output() {
        let temp = tempfile::TempDir::new().unwrap();
        std::fs::write(temp.path().join("file.txt"), "hello").unwrap();
        let provider = ScriptedProvider::new(vec![vec![
            ProviderEvent::TextDelta("ok".to_string()),
            ProviderEvent::TextDelta("fail".to_string()),
            read_call("call_after_error"),
            ProviderEvent::TextDelta("after".to_string()),
            ProviderEvent::Done,
        ]]);
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        let tools = ToolRuntime::new(temp.path()).unwrap();
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
        let mut streamed = Vec::new();
        let mut sink = |delta: &str| {
            streamed.push(delta.to_string());
            if delta == "fail" {
                anyhow::bail!("sink broke");
            }
            Ok(())
        };

        let error = agent
            .run_print_with_tools_streaming(
                &provider,
                "say hi",
                Some(&tools),
                Some(&session),
                temp.path(),
                Some(&mut sink),
            )
            .unwrap_err()
            .to_string();

        assert_eq!(error, "sink broke");
        assert_eq!(streamed, vec!["ok", "fail"]);
        let events = session.read_events().unwrap();
        assert_eq!(
            events
                .iter()
                .map(|event| event.event_type.as_str())
                .collect::<Vec<_>>(),
            vec!["user_input", "assistant_chunk"]
        );
        assert_eq!(assistant_chunk_text(&events), "okfail");
    }

    #[test]
    fn streaming_preserves_usage_accounting() {
        let provider = ScriptedProvider::new(vec![vec![
            ProviderEvent::TextDelta("hello".to_string()),
            ProviderEvent::Usage(Usage {
                input: 1,
                output: 2,
                cache_read: 3,
                cache_write: 4,
                total: 10,
            }),
            ProviderEvent::Done,
        ]]);
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
        let mut streamed = String::new();
        let mut sink = |delta: &str| {
            streamed.push_str(delta);
            Ok(())
        };

        let output = agent
            .run_print_with_tools_streaming(
                &provider,
                "say hi",
                None,
                None,
                Path::new("."),
                Some(&mut sink),
            )
            .unwrap();

        assert_eq!(streamed, "hello");
        assert_eq!(output.usage.unwrap().total, 10);
    }

    #[test]
    fn agent_streaming_batches_assistant_chunk_persistence() {
        let temp = tempfile::TempDir::new().unwrap();
        let deltas = (0..100)
            .map(|index| ProviderEvent::TextDelta(format!("{index},")))
            .chain(std::iter::once(ProviderEvent::Done))
            .collect::<Vec<_>>();
        let provider = ScriptedProvider::new(vec![deltas]);
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
        let mut sink = CapturingOutputSink::default();

        let output = agent
            .run_print_with_tools_streaming_output(
                &provider,
                "count",
                None,
                Some(&session),
                temp.path(),
                Some(&mut sink),
            )
            .unwrap();

        let expected = (0..100)
            .map(|index| format!("{index},"))
            .collect::<String>();
        assert_eq!(output.text, expected);
        let streamed = sink
            .outputs
            .iter()
            .filter_map(|event| match event {
                OutputEvent::AssistantDelta { text } => Some(text.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(streamed.len(), 100);
        assert_eq!(streamed.concat(), expected);
        let events = session.read_events().unwrap();
        let assistant_chunks = events
            .iter()
            .filter(|event| event.event_type == "assistant_chunk")
            .count();
        assert!(assistant_chunks < 100);
        assert_eq!(assistant_chunk_text(&events), expected);
        assert_eq!(
            events
                .iter()
                .filter(|event| event.event_type == "assistant_output")
                .count(),
            1
        );
    }

    #[test]
    fn text_then_tool_flushes_assistant_chunk_before_tool_call() {
        let temp = tempfile::TempDir::new().unwrap();
        std::fs::write(temp.path().join("file.txt"), "hello").unwrap();
        let provider = ScriptedProvider::new(vec![
            vec![
                ProviderEvent::TextDelta("before ".to_string()),
                ProviderEvent::TextDelta("tool".to_string()),
                read_call("call_1"),
                ProviderEvent::Done,
            ],
            vec![ProviderEvent::Done],
        ]);
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        let tools = ToolRuntime::new(temp.path()).unwrap();
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default());

        agent
            .run_print_with_tools(&provider, "read", Some(&tools), Some(&session), temp.path())
            .unwrap();

        let event_types = session
            .read_events()
            .unwrap()
            .into_iter()
            .map(|event| event.event_type)
            .collect::<Vec<_>>();
        assert_eq!(event_types[1], "assistant_chunk");
        assert_eq!(event_types[2], "tool_call");
    }

    #[test]
    fn provider_error_flushes_pending_assistant_chunk() {
        let temp = tempfile::TempDir::new().unwrap();
        let provider = FailingProvider {
            events: vec![ProviderEvent::TextDelta("partial".to_string())],
        };
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default());

        let error = agent
            .run_print_with_tools(&provider, "say", None, Some(&session), temp.path())
            .unwrap_err()
            .to_string();

        assert_eq!(error, "provider broke");
        let events = session.read_events().unwrap();
        assert_eq!(assistant_chunk_text(&events), "partial");
        assert!(!events
            .iter()
            .any(|event| event.event_type == "assistant_output"));
    }

    #[test]
    fn streaming_tool_turn_preserves_session_event_order() {
        let temp = tempfile::TempDir::new().unwrap();
        std::fs::write(temp.path().join("file.txt"), "hello").unwrap();
        let provider = ScriptedProvider::new(vec![
            vec![read_call("call_1"), ProviderEvent::Done],
            vec![
                ProviderEvent::TextDelta("read ".to_string()),
                ProviderEvent::TextDelta("complete".to_string()),
                ProviderEvent::Done,
            ],
        ]);
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        let tools = ToolRuntime::new(temp.path()).unwrap();
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
        let mut streamed = String::new();
        let mut sink = |delta: &str| {
            streamed.push_str(delta);
            Ok(())
        };

        let output = agent
            .run_print_with_tools_streaming(
                &provider,
                "read file",
                Some(&tools),
                Some(&session),
                temp.path(),
                Some(&mut sink),
            )
            .unwrap();

        assert_eq!(streamed, "read complete");
        assert_eq!(output.text, "read complete");
        let event_types = session
            .read_events()
            .unwrap()
            .into_iter()
            .map(|event| event.event_type)
            .collect::<Vec<_>>();
        assert_eq!(
            event_types,
            vec![
                "user_input",
                "tool_call",
                "tool_result",
                "assistant_chunk",
                "assistant_output"
            ]
        );
    }

    #[test]
    fn sink_error_during_activity_started_stops_before_dispatch() {
        let temp = tempfile::TempDir::new().unwrap();
        std::fs::write(temp.path().join("file.txt"), "hello").unwrap();
        let provider = ScriptedProvider::new(vec![
            vec![read_call("call_1"), ProviderEvent::Done],
            vec![ProviderEvent::Done],
        ]);
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        let tools = ToolRuntime::new(temp.path()).unwrap();
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
        let mut sink = FailingOutputSink::new(SinkFailurePoint::ActivityStarted);

        let error = agent
            .run_print_with_tools_streaming_output(
                &provider,
                "read file",
                Some(&tools),
                Some(&session),
                temp.path(),
                Some(&mut sink),
            )
            .unwrap_err()
            .to_string();

        assert_eq!(error, "sink activity broke");
        assert_eq!(provider.requests().len(), 1);
        let event_types = session
            .read_events()
            .unwrap()
            .into_iter()
            .map(|event| event.event_type)
            .collect::<Vec<_>>();
        assert_eq!(event_types, vec!["user_input", "tool_call"]);
    }

    #[test]
    fn sink_error_during_activity_finished_stops_without_continuation() {
        let temp = tempfile::TempDir::new().unwrap();
        std::fs::write(temp.path().join("file.txt"), "hello").unwrap();
        let provider = ScriptedProvider::new(vec![
            vec![read_call("call_1"), ProviderEvent::Done],
            vec![ProviderEvent::Done],
        ]);
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        let tools = ToolRuntime::new(temp.path()).unwrap();
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
        let mut sink = FailingOutputSink::new(SinkFailurePoint::ActivityFinished);

        let error = agent
            .run_print_with_tools_streaming_output(
                &provider,
                "read file",
                Some(&tools),
                Some(&session),
                temp.path(),
                Some(&mut sink),
            )
            .unwrap_err()
            .to_string();

        assert_eq!(error, "sink activity broke");
        assert_eq!(provider.requests().len(), 1);
        let event_types = session
            .read_events()
            .unwrap()
            .into_iter()
            .map(|event| event.event_type)
            .collect::<Vec<_>>();
        assert_eq!(event_types, vec!["user_input", "tool_call", "tool_result"]);
    }

    #[test]
    fn sink_error_during_tool_result_stops_without_continuation() {
        let temp = tempfile::TempDir::new().unwrap();
        std::fs::write(temp.path().join("file.txt"), "hello").unwrap();
        let provider = ScriptedProvider::new(vec![
            vec![read_call("call_1"), ProviderEvent::Done],
            vec![ProviderEvent::Done],
        ]);
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        let tools = ToolRuntime::new(temp.path()).unwrap();
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
        let mut sink = FailingOutputSink::new(SinkFailurePoint::ToolResult);

        let error = agent
            .run_print_with_tools_streaming_output(
                &provider,
                "read file",
                Some(&tools),
                Some(&session),
                temp.path(),
                Some(&mut sink),
            )
            .unwrap_err()
            .to_string();

        assert_eq!(error, "sink tool result broke");
        assert_eq!(provider.requests().len(), 1);
        let event_types = session
            .read_events()
            .unwrap()
            .into_iter()
            .map(|event| event.event_type)
            .collect::<Vec<_>>();
        assert_eq!(event_types, vec!["user_input", "tool_call", "tool_result"]);
    }

    #[test]
    fn context_usage_estimate_emits_before_first_provider_response_with_budget_max() {
        let provider = ScriptedProvider::new(vec![vec![
            ProviderEvent::TextDelta("hello".to_string()),
            ProviderEvent::Done,
        ]]);
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default())
            .with_context_budget(crate::context::ContextBudget {
                max_tokens: 777,
                reserve_tokens: 0,
                ..crate::context::ContextBudget::default()
            });
        let mut sink = CapturingOutputSink::default();

        agent
            .run_print_with_tools_streaming_output(
                &provider,
                "say hi",
                None,
                None,
                Path::new("."),
                Some(&mut sink),
            )
            .unwrap();

        assert!(matches!(sink.outputs[0], OutputEvent::UserPrompt { .. }));
        assert!(matches!(
            sink.outputs[1],
            OutputEvent::ContextUsage {
                current_tokens,
                max_tokens: 777,
            } if current_tokens > 0
        ));
        assert!(matches!(
            sink.outputs[2],
            OutputEvent::AssistantDelta { .. }
        ));
    }

    #[test]
    fn context_usage_emits_again_before_tool_continuation_request() {
        let temp = tempfile::TempDir::new().unwrap();
        std::fs::write(temp.path().join("file.txt"), "hello").unwrap();
        let provider = ScriptedProvider::new(vec![
            vec![read_call("call_1"), ProviderEvent::Done],
            vec![
                ProviderEvent::TextDelta("done".to_string()),
                ProviderEvent::Done,
            ],
        ]);
        let tools = ToolRuntime::new(temp.path()).unwrap();
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default())
            .with_context_budget(crate::context::ContextBudget {
                max_tokens: 888,
                reserve_tokens: 0,
                ..crate::context::ContextBudget::default()
            });
        let mut sink = CapturingOutputSink::default();

        agent
            .run_print_with_tools_streaming_output(
                &provider,
                "read file",
                Some(&tools),
                None,
                temp.path(),
                Some(&mut sink),
            )
            .unwrap();

        let usage_positions = sink
            .outputs
            .iter()
            .enumerate()
            .filter_map(|(index, event)| match event {
                OutputEvent::ContextUsage { max_tokens, .. } => {
                    assert_eq!(*max_tokens, 888);
                    Some(index)
                }
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(usage_positions.len(), 2);
        let tool_result_position = sink
            .outputs
            .iter()
            .position(|event| matches!(event, OutputEvent::ToolResult { .. }))
            .unwrap();
        let second_delta_position = sink
            .outputs
            .iter()
            .position(
                |event| matches!(event, OutputEvent::AssistantDelta { text } if text == "done"),
            )
            .unwrap();
        assert!(tool_result_position < usage_positions[1]);
        assert!(usage_positions[1] < second_delta_position);
    }

    #[test]
    fn context_usage_refreshes_from_provider_usage_input_tokens() {
        let provider = ScriptedProvider::new(vec![vec![
            ProviderEvent::Usage(Usage {
                input: 42,
                output: 9000,
                total: 9042,
                ..Usage::default()
            }),
            ProviderEvent::Done,
        ]]);
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default())
            .with_context_budget(crate::context::ContextBudget {
                max_tokens: 999,
                reserve_tokens: 0,
                ..crate::context::ContextBudget::default()
            });
        let mut sink = CapturingOutputSink::default();

        agent
            .run_print_with_tools_streaming_output(
                &provider,
                "usage",
                None,
                None,
                Path::new("."),
                Some(&mut sink),
            )
            .unwrap();

        assert!(sink.outputs.iter().any(|event| matches!(
            event,
            OutputEvent::ContextUsage {
                current_tokens: 42,
                max_tokens: 999,
            }
        )));
    }

    #[test]
    fn assistant_complete_after_tool_interleave_contains_current_segment_only() {
        let temp = tempfile::TempDir::new().unwrap();
        std::fs::write(temp.path().join("file.txt"), "file contents").unwrap();
        let provider = ScriptedProvider::new(vec![
            vec![
                ProviderEvent::TextDelta("I'll read.".to_string()),
                read_call("call_1"),
                ProviderEvent::Done,
            ],
            vec![
                ProviderEvent::TextDelta("Done.".to_string()),
                ProviderEvent::Done,
            ],
        ]);
        let tools = ToolRuntime::new(temp.path()).unwrap();
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
        let mut sink = CapturingOutputSink::default();

        let output = agent
            .run_print_with_tools_streaming_output(
                &provider,
                "inspect file",
                Some(&tools),
                None,
                temp.path(),
                Some(&mut sink),
            )
            .unwrap();

        assert_eq!(output.text, "I'll read.Done.");
        assert_eq!(sink.text, "I'll read.Done.");
        assert!(matches!(
            sink.outputs.as_slice(),
            [
                OutputEvent::UserPrompt { .. },
                OutputEvent::ContextUsage { .. },
                OutputEvent::AssistantDelta { text: first },
                OutputEvent::AssistantComplete { text: first_complete },
                OutputEvent::ToolResult { .. },
                OutputEvent::ContextUsage { .. },
                OutputEvent::AssistantDelta { text: second },
                OutputEvent::AssistantComplete { text: complete },
            ] if first == "I'll read."
                && first_complete == "I'll read."
                && second == "Done."
                && complete == "Done."
        ));
    }

    #[test]
    fn assistant_complete_emitted_before_tool_result_for_pre_tool_segment_recovery() {
        let temp = tempfile::TempDir::new().unwrap();
        std::fs::write(temp.path().join("file.txt"), "file contents").unwrap();
        let provider = ScriptedProvider::new(vec![
            vec![
                ProviderEvent::TextDelta("I'll read.".to_string()),
                read_call("call_1"),
                ProviderEvent::Done,
            ],
            vec![
                ProviderEvent::TextDelta("Done.".to_string()),
                ProviderEvent::Done,
            ],
        ]);
        let tools = ToolRuntime::new(temp.path()).unwrap();
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
        let mut sink = CapturingOutputSink::default();

        let output = agent
            .run_print_with_tools_streaming_output(
                &provider,
                "inspect file",
                Some(&tools),
                None,
                temp.path(),
                Some(&mut sink),
            )
            .unwrap();

        assert_eq!(output.text, "I'll read.Done.");
        assert!(matches!(
            sink.outputs.as_slice(),
            [
                OutputEvent::UserPrompt { .. },
                OutputEvent::ContextUsage { .. },
                OutputEvent::AssistantDelta { text: first_delta },
                OutputEvent::AssistantComplete { text: first_complete },
                OutputEvent::ToolResult { .. },
                OutputEvent::ContextUsage { .. },
                OutputEvent::AssistantDelta { text: second_delta },
                OutputEvent::AssistantComplete { text: second_complete },
            ] if first_delta == "I'll read."
                && first_complete == "I'll read."
                && second_delta == "Done."
                && second_complete == "Done."
        ));
    }

    #[test]
    fn lifecycle_events_wrap_tool_result_without_persistence_or_provider_changes() {
        let temp = tempfile::TempDir::new().unwrap();
        std::fs::write(temp.path().join("file.txt"), "hello").unwrap();
        let provider = ScriptedProvider::new(vec![
            vec![read_call("call_1"), ProviderEvent::Done],
            vec![
                ProviderEvent::TextDelta("done".to_string()),
                ProviderEvent::Done,
            ],
        ]);
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        let tools = ToolRuntime::new(temp.path()).unwrap();
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
        let mut sink = CapturingOutputSink::default();

        agent
            .run_print_with_tools_streaming_output(
                &provider,
                "read file",
                Some(&tools),
                Some(&session),
                temp.path(),
                Some(&mut sink),
            )
            .unwrap();

        assert!(matches!(sink.outputs[0], OutputEvent::UserPrompt { .. }));
        assert!(
            matches!(sink.activities[0], ActivityEvent::Started { ref id, .. } if id.as_str() == "call_1")
        );
        assert!(
            matches!(sink.activities[1], ActivityEvent::Finished { ref id, status: ActivityStatus::Success, .. } if id.as_str() == "call_1")
        );
        assert_eq!(sink.activities.len(), 2);
        assert!(matches!(
            sink.outputs
                .iter()
                .find(|event| matches!(event, OutputEvent::ToolResult { .. })),
            Some(OutputEvent::ToolResult { .. })
        ));

        let requests = provider.requests();
        assert_eq!(requests[1].tool_results[0].output, "hello");
        let event_types = session
            .read_events()
            .unwrap()
            .into_iter()
            .map(|event| event.event_type)
            .collect::<Vec<_>>();
        assert_eq!(
            event_types,
            vec![
                "user_input",
                "tool_call",
                "tool_result",
                "assistant_chunk",
                "assistant_output"
            ]
        );
    }

    #[test]
    fn tool_result_reconciliation_does_not_emit_redundant_final_activity_delta() {
        let temp = tempfile::TempDir::new().unwrap();
        std::fs::write(temp.path().join("file.txt"), "hello").unwrap();
        let provider = ScriptedProvider::new(vec![
            vec![read_call("call_1"), ProviderEvent::Done],
            vec![ProviderEvent::Done],
        ]);
        let tools = ToolRuntime::new(temp.path()).unwrap();
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
        let mut sink = CapturingOutputSink::default();

        agent
            .run_print_with_tools_streaming_output(
                &provider,
                "read file",
                Some(&tools),
                None,
                temp.path(),
                Some(&mut sink),
            )
            .unwrap();

        assert!(sink
            .activities
            .iter()
            .all(|event| !matches!(event, ActivityEvent::Delta { .. })));
        assert!(sink
            .outputs
            .iter()
            .any(|event| matches!(event, OutputEvent::ToolResult { .. })));
    }

    #[test]
    fn fallback_tool_result_uses_display_activity_id_without_provider_continuation_change() {
        let temp = tempfile::TempDir::new().unwrap();
        std::fs::write(temp.path().join("file.txt"), "hello").unwrap();
        let provider = ScriptedProvider::new(vec![
            vec![read_call(""), ProviderEvent::Done],
            vec![ProviderEvent::Done],
        ]);
        let tools = ToolRuntime::new(temp.path()).unwrap();
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
        let mut sink = CapturingOutputSink::default();

        agent
            .run_print_with_tools_streaming_output(
                &provider,
                "read file",
                Some(&tools),
                None,
                temp.path(),
                Some(&mut sink),
            )
            .unwrap();

        assert!(matches!(
            sink.outputs.iter().find(|event| matches!(event, OutputEvent::ToolResult { .. })),
            Some(OutputEvent::ToolResult { call, .. }) if call.id == "turn-0/tool-0-read"
        ));
        let requests = provider.requests();
        assert_eq!(requests[1].tool_results[0].call_id, "");
    }

    #[test]
    fn fallback_activity_ids_include_per_call_index() {
        let first = ToolCall {
            id: String::new(),
            name: "read".to_string(),
            arguments: json!({}),
        };
        let second = ToolCall {
            id: String::new(),
            name: "read".to_string(),
            arguments: json!({}),
        };
        assert_eq!(
            activity_id_for_call(2, 0, &first).as_str(),
            "turn-2/tool-0-read"
        );
        assert_eq!(
            activity_id_for_call(2, 1, &second).as_str(),
            "turn-2/tool-1-read"
        );
    }

    #[test]
    fn agent_continues_after_one_tool_result_and_records_session_events() {
        let temp = tempfile::TempDir::new().unwrap();
        std::fs::write(temp.path().join("file.txt"), "hello").unwrap();
        let provider = ScriptedProvider::new(vec![
            vec![read_call("call_1"), ProviderEvent::Done],
            vec![
                ProviderEvent::TextDelta("read complete".to_string()),
                ProviderEvent::Done,
            ],
        ]);
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        let tools = ToolRuntime::new(temp.path()).unwrap();
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default());

        let output = agent
            .run_print_with_tools(
                &provider,
                "read file",
                Some(&tools),
                Some(&session),
                temp.path(),
            )
            .unwrap();

        assert_eq!(output.text, "read complete");
        assert_eq!(output.tool_results[0].content, "hello");
        let requests = provider.requests();
        assert_eq!(requests.len(), 2);
        assert!(requests[0].tool_results.is_empty());
        assert_eq!(requests[1].response_items[0]["type"], "function_call");
        assert_eq!(requests[1].response_items[0]["call_id"], "call_1");
        assert_eq!(
            requests[1].response_items[1]["type"],
            "function_call_output"
        );
        assert_eq!(requests[1].response_items[1]["output"], "hello");
        assert_eq!(requests[1].tool_results[0].call_id, "call_1");
        assert_eq!(requests[1].tool_results[0].output, "hello");

        let event_types = session
            .read_events()
            .unwrap()
            .into_iter()
            .map(|event| event.event_type)
            .collect::<Vec<_>>();
        assert_eq!(
            event_types,
            vec![
                "user_input",
                "tool_call",
                "tool_result",
                "assistant_chunk",
                "assistant_output"
            ]
        );
    }

    #[test]
    fn visible_tool_blocks_do_not_change_provider_continuation() {
        let temp = tempfile::TempDir::new().unwrap();
        std::fs::write(temp.path().join("file.txt"), "hello").unwrap();
        let provider = ScriptedProvider::new(vec![
            vec![read_call("call_1"), ProviderEvent::Done],
            vec![
                ProviderEvent::TextDelta("done".to_string()),
                ProviderEvent::Done,
            ],
        ]);
        let tools = ToolRuntime::new(temp.path()).unwrap();
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
        let mut sink = CapturingOutputSink::default();

        let output = agent
            .run_print_with_tools_streaming_output(
                &provider,
                "read file",
                Some(&tools),
                None,
                temp.path(),
                Some(&mut sink),
            )
            .unwrap();

        assert_eq!(sink.blocks.len(), 1);
        assert!(sink.blocks[0].contains("--- TOOL START: read ---"));
        assert!(sink.blocks[0].contains("OUTPUT:\nhello"));
        assert_eq!(output.tool_results[0].content, "hello");
        assert!(!output.tool_results[0].content.contains("TOOL START"));
        let requests = provider.requests();
        assert_eq!(requests[1].tool_results[0].output, "hello");
        assert_eq!(requests[1].response_items[1]["output"], "hello");
        assert!(!requests[1].tool_results[0].output.contains("TOOL START"));
    }

    #[test]
    fn visible_tool_blocks_capture_two_iterations_in_order() {
        let temp = tempfile::TempDir::new().unwrap();
        std::fs::write(temp.path().join("file.txt"), "hello").unwrap();
        std::fs::write(temp.path().join("other.txt"), "world").unwrap();
        let provider = ScriptedProvider::new(vec![
            vec![read_call("call_1"), ProviderEvent::Done],
            vec![
                ProviderEvent::ToolCall(ToolCall {
                    id: "call_2".to_string(),
                    name: "read".to_string(),
                    arguments: json!({"path":"other.txt"}),
                }),
                ProviderEvent::Done,
            ],
            vec![
                ProviderEvent::TextDelta("done".to_string()),
                ProviderEvent::Done,
            ],
        ]);
        let tools = ToolRuntime::new(temp.path()).unwrap();
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
        let mut sink = CapturingOutputSink::default();

        agent
            .run_print_with_tools_streaming_output(
                &provider,
                "read twice",
                Some(&tools),
                None,
                temp.path(),
                Some(&mut sink),
            )
            .unwrap();

        assert_eq!(sink.blocks.len(), 2);
        assert!(sink.blocks[0].contains("PATH: file.txt"));
        assert!(sink.blocks[1].contains("PATH: other.txt"));
        assert!(sink.blocks[0].contains("OUTPUT:\nhello"));
        assert!(sink.blocks[1].contains("OUTPUT:\nworld"));
    }

    #[test]
    fn visible_tool_blocks_display_failures_and_preserve_raw_failure_content() {
        let temp = tempfile::TempDir::new().unwrap();
        let provider = ScriptedProvider::new(vec![
            vec![
                ProviderEvent::ToolCall(ToolCall {
                    id: "call_bad".to_string(),
                    name: "read".to_string(),
                    arguments: json!({"path":"missing.txt"}),
                }),
                ProviderEvent::Done,
            ],
            vec![
                ProviderEvent::TextDelta("handled".to_string()),
                ProviderEvent::Done,
            ],
        ]);
        let tools = ToolRuntime::new(temp.path()).unwrap();
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
        let mut sink = CapturingOutputSink::default();

        let output = agent
            .run_print_with_tools_streaming_output(
                &provider,
                "read missing",
                Some(&tools),
                None,
                temp.path(),
                Some(&mut sink),
            )
            .unwrap();

        assert_eq!(sink.blocks.len(), 1);
        assert!(sink.blocks[0].contains("STATUS: failure"));
        assert!(sink.blocks[0].contains("OUTPUT:"));
        assert_eq!(output.tool_results.len(), 1);
        let requests = provider.requests();
        assert_eq!(
            requests[1].tool_results[0].output,
            output.tool_results[0].content
        );
        assert!(!requests[1].tool_results[0].output.contains("TOOL START"));
    }

    #[test]
    fn visible_tool_blocks_preserve_session_tool_result_content() {
        let temp = tempfile::TempDir::new().unwrap();
        std::fs::write(temp.path().join("file.txt"), "hello").unwrap();
        let provider = ScriptedProvider::new(vec![
            vec![read_call("call_1"), ProviderEvent::Done],
            vec![ProviderEvent::Done],
        ]);
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        let tools = ToolRuntime::new(temp.path()).unwrap();
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
        let mut sink = CapturingOutputSink::default();

        agent
            .run_print_with_tools_streaming_output(
                &provider,
                "read file",
                Some(&tools),
                Some(&session),
                temp.path(),
                Some(&mut sink),
            )
            .unwrap();

        let events = session.read_events().unwrap();
        let tool_result = events
            .iter()
            .find(|event| event.event_type == "tool_result")
            .unwrap();
        assert_eq!(tool_result.payload["result"]["content"], "hello");
        assert!(!tool_result.payload.to_string().contains("TOOL START"));
    }

    #[test]
    fn agent_executes_parallel_subagents_tool_call_and_continues() {
        let temp = tempfile::TempDir::new().unwrap();
        let provider = ScriptedProvider::new(vec![
            vec![
                ProviderEvent::ToolCall(ToolCall {
                    id: "call_subagents".to_string(),
                    name: "parallel_subagents".to_string(),
                    arguments: json!({"tasks":[{"intent":"inspect"}],"concurrency":1}),
                }),
                ProviderEvent::Done,
            ],
            vec![
                ProviderEvent::TextDelta("aggregated".to_string()),
                ProviderEvent::Done,
            ],
        ]);
        let captured_args = Arc::new(Mutex::new(Vec::new()));
        let captured_args_for_runner = Arc::clone(&captured_args);
        let tools = ToolRuntime::new(temp.path())
            .unwrap()
            .with_parallel_subagents(move |arguments, _context| {
                captured_args_for_runner.lock().unwrap().push(arguments);
                ToolResult {
                    tool_name: "parallel_subagents".to_string(),
                    success: true,
                    content: "{\"summary\":{\"total\":1,\"completed\":1}}".to_string(),
                    metadata: json!({}),
                }
            });
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default());

        let output = agent
            .run_print_with_tools(&provider, "delegate", Some(&tools), None, temp.path())
            .unwrap();

        assert_eq!(output.text, "aggregated");
        assert_eq!(
            captured_args.lock().unwrap()[0]["tasks"][0]["intent"],
            "inspect"
        );
        let requests = provider.requests();
        assert_eq!(requests.len(), 2);
        assert_eq!(requests[1].tool_results[0].call_id, "call_subagents");
        assert_eq!(requests[1].tool_results[0].tool_name, "parallel_subagents");
    }

    #[test]
    fn duplicate_tool_call_is_blocked_before_second_dispatch() {
        let temp = tempfile::TempDir::new().unwrap();
        std::fs::write(temp.path().join("file.txt"), "hello").unwrap();
        let provider = ScriptedProvider::new(vec![
            vec![read_call("call_1"), ProviderEvent::Done],
            vec![read_call("call_1"), ProviderEvent::Done],
            vec![
                ProviderEvent::TextDelta("unreachable".to_string()),
                ProviderEvent::Done,
            ],
        ]);
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        let tools = ToolRuntime::new(temp.path()).unwrap();
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
        let mut sink = CapturingOutputSink::default();

        let error = agent
            .run_print_with_tools_streaming_output(
                &provider,
                "read twice",
                Some(&tools),
                Some(&session),
                temp.path(),
                Some(&mut sink),
            )
            .unwrap_err()
            .to_string();

        assert_eq!(error, "duplicate tool call suppressed");
        assert_eq!(provider.requests().len(), 2);
        assert_eq!(sink.activities.len(), 2);
        assert_eq!(sink.blocks.len(), 1);
        let events = session.read_events().unwrap();
        assert_eq!(
            events
                .iter()
                .filter(|event| event.event_type == "tool_call")
                .count(),
            1
        );
        assert_eq!(
            events
                .iter()
                .filter(|event| event.event_type == "tool_result")
                .count(),
            1
        );
        assert!(!error.contains("file.txt"));
        assert!(!error.contains("hello"));
    }

    #[test]
    fn same_turn_duplicate_tool_call_is_blocked() {
        let temp = tempfile::TempDir::new().unwrap();
        std::fs::write(temp.path().join("file.txt"), "hello").unwrap();
        let provider = ScriptedProvider::new(vec![vec![
            read_call("call_1"),
            read_call("call_1"),
            ProviderEvent::Done,
        ]]);
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        let tools = ToolRuntime::new(temp.path()).unwrap();
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
        let mut sink = CapturingOutputSink::default();

        let error = agent
            .run_print_with_tools_streaming_output(
                &provider,
                "read twice",
                Some(&tools),
                Some(&session),
                temp.path(),
                Some(&mut sink),
            )
            .unwrap_err()
            .to_string();

        assert_eq!(error, "duplicate tool call suppressed");
        assert_eq!(provider.requests().len(), 1);
        assert_eq!(sink.activities.len(), 2);
        let events = session.read_events().unwrap();
        assert_eq!(
            events
                .iter()
                .filter(|event| event.event_type == "tool_call")
                .count(),
            1
        );
        assert_eq!(
            events
                .iter()
                .filter(|event| event.event_type == "tool_result")
                .count(),
            1
        );
    }

    #[test]
    fn tool_calls_with_different_arguments_are_not_duplicates() {
        let temp = tempfile::TempDir::new().unwrap();
        std::fs::write(temp.path().join("file.txt"), "hello").unwrap();
        let provider = ScriptedProvider::new(vec![
            vec![
                ProviderEvent::ToolCall(ToolCall {
                    id: "same_id".to_string(),
                    name: "read".to_string(),
                    arguments: json!({"path":"file.txt","offset":0}),
                }),
                ProviderEvent::Done,
            ],
            vec![
                ProviderEvent::ToolCall(ToolCall {
                    id: "same_id".to_string(),
                    name: "read".to_string(),
                    arguments: json!({"path":"file.txt","offset":1}),
                }),
                ProviderEvent::Done,
            ],
            vec![
                ProviderEvent::ToolCall(ToolCall {
                    id: "other_id".to_string(),
                    name: "read".to_string(),
                    arguments: json!({"path":"file.txt","offset":1}),
                }),
                ProviderEvent::Done,
            ],
            vec![ProviderEvent::Done],
        ]);
        let tools = ToolRuntime::new(temp.path()).unwrap();
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default());

        let output = agent
            .run_print_with_tools(&provider, "read offsets", Some(&tools), None, temp.path())
            .unwrap();

        assert_eq!(output.tool_results.len(), 3);
        assert_eq!(provider.requests().len(), 4);
    }

    #[test]
    fn agent_supports_multiple_tool_iterations() {
        let temp = tempfile::TempDir::new().unwrap();
        std::fs::write(temp.path().join("file.txt"), "hello").unwrap();
        let provider = ScriptedProvider::new(vec![
            vec![read_call("call_1"), ProviderEvent::Done],
            vec![read_call("call_2"), ProviderEvent::Done],
            vec![
                ProviderEvent::TextDelta("done".to_string()),
                ProviderEvent::Done,
            ],
        ]);
        let tools = ToolRuntime::new(temp.path()).unwrap();
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default());

        let output = agent
            .run_print_with_tools(&provider, "read twice", Some(&tools), None, temp.path())
            .unwrap();

        assert_eq!(output.text, "done");
        assert_eq!(output.tool_results.len(), 2);
        assert_eq!(provider.requests().len(), 3);
    }

    #[test]
    fn agent_continues_past_eight_tool_iterations() {
        let temp = tempfile::TempDir::new().unwrap();
        std::fs::write(temp.path().join("file.txt"), "hello").unwrap();
        let mut responses = (0..9)
            .map(|index| vec![read_call(&format!("call_{index}")), ProviderEvent::Done])
            .collect::<Vec<_>>();
        responses.push(vec![
            ProviderEvent::TextDelta("done".to_string()),
            ProviderEvent::Done,
        ]);
        let provider = ScriptedProvider::new(responses);
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        let tools = ToolRuntime::new(temp.path()).unwrap();
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default());

        let output = agent
            .run_print_with_tools(&provider, "loop", Some(&tools), Some(&session), temp.path())
            .unwrap();

        assert_eq!(output.text, "done");
        assert_eq!(output.tool_results.len(), 9);
        assert_eq!(provider.requests().len(), 10);
        let events = session.read_events().unwrap();
        assert!(!events.iter().any(|event| event.event_type == "diagnostic"));
    }

    #[test]
    fn prompt_context_includes_compaction_summary() {
        let temp = tempfile::TempDir::new().unwrap();
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        session
            .append(&SessionEvent::new(
                "context_compaction",
                session.id().to_string(),
                temp.path().to_path_buf(),
                json!({"summary":"summary line"}),
            ))
            .unwrap();
        session
            .append(&SessionEvent::new(
                "user_input",
                session.id().to_string(),
                temp.path().to_path_buf(),
                json!({"text":"recent line"}),
            ))
            .unwrap();
        let provider = ScriptedProvider::new(vec![vec![ProviderEvent::Done]]);
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default());

        agent
            .run_print_with_tools(&provider, "next", None, Some(&session), temp.path())
            .unwrap();

        let requests = provider.requests();
        assert!(requests[0].messages[0].content.contains("summary line"));
        assert!(requests[0].messages[0].content.contains("recent line"));
    }

    #[test]
    fn context_cache_records_write_error_status() {
        let temp = tempfile::TempDir::new().unwrap();
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        let cache_file = temp.path().join("cache-file");
        std::fs::write(&cache_file, "not a directory").unwrap();
        let provider = ScriptedProvider::new(vec![vec![ProviderEvent::Done]]);
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default())
            .with_context_cache_dir(cache_file);

        agent
            .run_print_with_tools(&provider, "same", None, Some(&session), temp.path())
            .unwrap();

        let cache_event = session
            .read_events()
            .unwrap()
            .into_iter()
            .find(|event| event.event_type == "context_cache")
            .unwrap();
        assert_eq!(cache_event.payload["status"], "write_error");
        assert!(cache_event.payload["key"].as_str().is_some());
        assert!(cache_event.payload["token_estimate"].as_u64().is_some());
        let diagnostic = cache_event.payload.to_string();
        assert!(!diagnostic.contains("same"));
        assert!(!diagnostic.contains("not a directory"));
    }

    #[test]
    fn context_cache_records_read_error_status() {
        let temp = tempfile::TempDir::new().unwrap();
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        let cache_dir = temp.path().join("cache");
        std::fs::create_dir(&cache_dir).unwrap();
        let provider = ScriptedProvider::new(vec![vec![ProviderEvent::Done]]);
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default())
            .with_context_cache_dir(cache_dir.clone());
        let messages = agent.build_messages("same", Some(&session)).unwrap();
        let key = ContextCache::key(
            &agent.provider_id,
            &agent.model,
            &agent.system_prompt,
            &messages,
            &[],
        );
        std::fs::write(cache_dir.join(format!("{key}.json")), "not json").unwrap();

        agent
            .run_print_with_tools(&provider, "same", None, Some(&session), temp.path())
            .unwrap();

        let cache_event = session
            .read_events()
            .unwrap()
            .into_iter()
            .find(|event| event.event_type == "context_cache")
            .unwrap();
        assert_eq!(cache_event.payload["status"], "read_error");
        assert_eq!(cache_event.payload["key"], key);
        assert!(!cache_event.payload.to_string().contains("same"));
    }

    #[test]
    fn agent_session_normalizes_empty_provider_and_model() {
        let agent = AgentSession::new("  ", &[], &SkillDiscovery::default()).with_provider_id("  ");

        assert_eq!(agent.model, "model");
        assert_eq!(agent.provider_id, "provider");
    }

    #[test]
    fn context_cache_records_provider_aware_keys() {
        let temp = tempfile::TempDir::new().unwrap();
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let openai_session = manager.create().unwrap();
        let codex_session = manager.create().unwrap();
        let cache_dir = temp.path().join("cache");
        let openai_provider = ScriptedProvider::new(vec![vec![ProviderEvent::Done]]);
        let codex_provider = ScriptedProvider::new(vec![vec![ProviderEvent::Done]]);
        let openai_agent = AgentSession::new("model", &[], &SkillDiscovery::default())
            .with_provider_id("openai")
            .with_context_cache_dir(cache_dir.clone());
        let codex_agent = AgentSession::new("model", &[], &SkillDiscovery::default())
            .with_provider_id("openai-codex")
            .with_context_cache_dir(cache_dir);

        openai_agent
            .run_print_with_tools(
                &openai_provider,
                "same",
                None,
                Some(&openai_session),
                temp.path(),
            )
            .unwrap();
        codex_agent
            .run_print_with_tools(
                &codex_provider,
                "same",
                None,
                Some(&codex_session),
                temp.path(),
            )
            .unwrap();

        let openai_key = openai_session
            .read_events()
            .unwrap()
            .into_iter()
            .find(|event| event.event_type == "context_cache")
            .unwrap()
            .payload["key"]
            .as_str()
            .unwrap()
            .to_string();
        let codex_key = codex_session
            .read_events()
            .unwrap()
            .into_iter()
            .find(|event| event.event_type == "context_cache")
            .unwrap()
            .payload["key"]
            .as_str()
            .unwrap()
            .to_string();
        assert_ne!(openai_key, codex_key);
    }

    #[test]
    fn auto_compaction_runs_before_provider_when_threshold_exceeded() {
        let temp = tempfile::TempDir::new().unwrap();
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        session
            .append(&SessionEvent::new(
                "user_input",
                session.id().to_string(),
                temp.path().to_path_buf(),
                json!({"text":"x".repeat(1200)}),
            ))
            .unwrap();
        let provider = ScriptedProvider::new(vec![vec![ProviderEvent::Done]]);
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default())
            .with_context_budget(crate::context::ContextBudget {
                max_tokens: 220,
                reserve_tokens: 20,
                keep_recent_tokens: 40,
                ..crate::context::ContextBudget::default()
            });

        agent
            .run_print_with_tools(&provider, "next", None, Some(&session), temp.path())
            .unwrap();

        let events = session.read_events().unwrap();
        assert!(events
            .iter()
            .any(|event| event.event_type == "context_compaction"));
        assert!(events.iter().any(|event| {
            event.event_type == "context_cache"
                && event.payload["status"].as_str() == Some("auto_compacted")
        }));
    }

    #[test]
    fn auto_compaction_hard_fails_when_reduction_is_impossible() {
        let temp = tempfile::TempDir::new().unwrap();
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        session
            .append(&SessionEvent::new(
                "user_input",
                session.id().to_string(),
                temp.path().to_path_buf(),
                json!({"text":"tiny"}),
            ))
            .unwrap();
        let provider = ScriptedProvider::new(vec![vec![ProviderEvent::Done]]);
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default())
            .with_context_budget(crate::context::ContextBudget {
                max_tokens: 1,
                reserve_tokens: 0,
                keep_recent_tokens: 1,
                ..crate::context::ContextBudget::default()
            });

        let error = agent
            .run_print_with_tools(&provider, "next", None, Some(&session), temp.path())
            .unwrap_err()
            .to_string();

        assert!(error.contains("context compaction") || error.contains("estimated context"));
        assert!(provider.requests().is_empty());
    }

    #[test]
    fn system_prompt_includes_agents_and_skill_names() {
        let instructions = vec![InstructionFile {
            kind: InstructionSourceKind::Repository,
            path: PathBuf::from("/repo/AGENTS.md"),
            content: "repo rules".to_string(),
        }];
        let mut skills = SkillDiscovery::default();
        skills.skills.insert(
            "review".to_string(),
            Skill {
                name: "review".to_string(),
                path: PathBuf::from("/repo/.agents/skills/review/SKILL.md"),
                frontmatter: BTreeMap::<String, Value>::new(),
                body: "review skill".to_string(),
            },
        );

        let prompt = build_system_prompt(&instructions, &skills);
        assert!(prompt.contains("repo rules"));
        assert!(prompt.contains("/repo/AGENTS.md"));
        assert!(prompt.contains("- review"));
        assert!(prompt.contains("Available built-in tools"));
    }
}
