use super::*;
use crate::{
    context::project_provider_request_input_tokens,
    output::{ActivityKind, ActivityStatus},
    providers::{ProviderEvent, ProviderToolResult},
    sessions::SessionEvent,
};
use serde_json::json;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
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
            OutputEvent::BashCommand { .. }
            | OutputEvent::AssistantComplete { .. }
            | OutputEvent::ContextUsage { .. }
            | OutputEvent::ThinkingSummaryDelta { .. }
            | OutputEvent::ThinkingSummaryComplete { .. }
            | OutputEvent::Diagnostic { .. }
            | OutputEvent::HookDiagnostic { .. }
            | OutputEvent::ToolStarted { .. } => {}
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

struct ProbeActivitySink {
    outputs: Vec<OutputEvent>,
    activities: Vec<ActivityEvent>,
    sender_events: Arc<Mutex<Vec<ActivityEvent>>>,
    probe: Arc<dyn Fn(&ActivityEvent) + Send + Sync>,
}

impl ProbeActivitySink {
    fn new(probe: impl Fn(&ActivityEvent) + Send + Sync + 'static) -> Self {
        Self {
            outputs: Vec::new(),
            activities: Vec::new(),
            sender_events: Arc::new(Mutex::new(Vec::new())),
            probe: Arc::new(probe),
        }
    }
}

impl AgentOutputSink for ProbeActivitySink {
    fn assistant_delta(&mut self, _text: &str) -> anyhow::Result<()> {
        Ok(())
    }

    fn output_event(&mut self, event: OutputEvent) -> anyhow::Result<()> {
        self.outputs.push(event);
        Ok(())
    }

    fn activity_event(&mut self, event: ActivityEvent) -> anyhow::Result<()> {
        self.activities.push(event);
        Ok(())
    }

    fn activity_sender(&self) -> Option<ActivitySender> {
        let events = Arc::clone(&self.sender_events);
        let probe = Arc::clone(&self.probe);
        Some(Arc::new(move |event| {
            probe(&event);
            events.lock().unwrap().push(event);
        }))
    }

    fn tool_block(&mut self, _block: &str) -> anyhow::Result<()> {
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
        on_event: &mut dyn FnMut(ProviderEvent) -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        self.requests
            .lock()
            .unwrap()
            .push(request.to_owned_request());
        let events = self.responses.lock().unwrap().pop().unwrap_or_default();
        for event in events {
            on_event(event)?;
        }
        Ok(())
    }
}

#[test]
fn request_token_projection_cache_projects_only_appended_turn_items() {
    let base_items = vec![ProviderConversationItem::Message(ChatMessage::user(
        "hello",
    ))];
    let first_turn_item = ProviderConversationItem::Message(ChatMessage::assistant("reading"));
    let second_turn_item = ProviderConversationItem::ToolResult(ProviderToolResult {
        call_id: "call_1".to_string(),
        tool_name: "read".to_string(),
        success: true,
        output: "file text".to_string(),
    });
    let mut turn_items = vec![first_turn_item.clone()];
    let mut cache = RequestTokenProjectionCache::new("local-ai", "model", &base_items);

    let initial = cache.initial_projection();
    let first = cache.project_turn_items(&turn_items);
    let first_again = cache.project_turn_items(&turn_items);
    turn_items.push(second_turn_item.clone());
    let second = cache.project_turn_items(&turn_items);

    let full_first = ProviderRequest::from_conversation(
        "model",
        base_items
            .iter()
            .cloned()
            .chain(std::iter::once(first_turn_item))
            .collect(),
    );
    let full_second = ProviderRequest::from_conversation(
        "model",
        base_items.into_iter().chain(turn_items).collect(),
    );

    assert_eq!(initial.tokens, 6);
    assert_eq!(
        first,
        project_provider_request_input_tokens("local-ai", &full_first)
    );
    assert_eq!(first_again, first);
    assert_eq!(
        second,
        project_provider_request_input_tokens("local-ai", &full_second)
    );
}

struct CancelingProvider {
    cancel: Arc<AtomicBool>,
    requests: Mutex<Vec<ProviderRequest>>,
}

impl CancelingProvider {
    fn new(cancel: Arc<AtomicBool>) -> Self {
        Self {
            cancel,
            requests: Mutex::new(Vec::new()),
        }
    }
}

impl Provider for CancelingProvider {
    fn stream(
        &self,
        request: ProviderRequest,
        on_event: &mut dyn FnMut(ProviderEvent) -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        self.requests
            .lock()
            .unwrap()
            .push(request.to_owned_request());
        on_event(read_call("cancel_read"))?;
        self.cancel.store(true, Ordering::SeqCst);
        on_event(ProviderEvent::TextDelta("ignored".to_string()))?;
        Ok(())
    }
}

struct ActiveCancelingProvider {
    cancel: Arc<AtomicBool>,
    sent_events: Arc<Mutex<usize>>,
    total_events: usize,
}

impl ActiveCancelingProvider {
    fn new(cancel: Arc<AtomicBool>, total_events: usize) -> Self {
        Self {
            cancel,
            sent_events: Arc::new(Mutex::new(0)),
            total_events,
        }
    }

    fn sent_events(&self) -> usize {
        *self.sent_events.lock().unwrap()
    }
}

impl Provider for ActiveCancelingProvider {
    fn stream(
        &self,
        _request: ProviderRequest,
        on_event: &mut dyn FnMut(ProviderEvent) -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        for index in 0..self.total_events {
            *self.sent_events.lock().unwrap() += 1;
            on_event(ProviderEvent::TextDelta(format!("chunk-{index}")))?;
            if index == 0 {
                self.cancel.store(true, Ordering::SeqCst);
            }
        }
        Ok(())
    }
}

struct FailingProvider {
    events: Vec<ProviderEvent>,
}

struct PostToolContinuationFailingProvider {
    requests: Mutex<Vec<ProviderRequest>>,
}

impl PostToolContinuationFailingProvider {
    fn requests(&self) -> Vec<ProviderRequest> {
        self.requests.lock().unwrap().clone()
    }
}

impl Provider for PostToolContinuationFailingProvider {
    fn stream(
        &self,
        request: ProviderRequest,
        on_event: &mut dyn FnMut(ProviderEvent) -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        let is_continuation = !request.tool_results().is_empty();
        self.requests
            .lock()
            .unwrap()
            .push(request.to_owned_request());
        if is_continuation {
            anyhow::bail!("provider stream no semantic progress before timeout");
        }
        on_event(read_call("call_final"))?;
        on_event(ProviderEvent::Done)?;
        Ok(())
    }
}

struct ParentSubagentProvider {
    requests: Mutex<Vec<ProviderRequest>>,
}

impl ParentSubagentProvider {
    fn requests(&self) -> Vec<ProviderRequest> {
        self.requests.lock().unwrap().clone()
    }
}

impl Provider for ParentSubagentProvider {
    fn stream(
        &self,
        request: ProviderRequest,
        on_event: &mut dyn FnMut(ProviderEvent) -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        let is_tool_continuation = !request.tool_results().is_empty();
        let is_child = request
            .messages()
            .last()
            .is_some_and(|message| message.content.contains("Subagent g1 task intent"));
        self.requests
            .lock()
            .unwrap()
            .push(request.to_owned_request());
        if is_tool_continuation {
            on_event(ProviderEvent::TextDelta("parent done".to_string()))?;
        } else if is_child {
            on_event(ProviderEvent::TextDelta("child raw output".to_string()))?;
        } else {
            on_event(ProviderEvent::ToolCall(ToolCall {
                id: "parent_subagents".to_string(),
                name: "parallel_subagents".to_string(),
                arguments: json!({"tasks":[{"intent":"child intent"}],"concurrency":1}),
            }))?;
        }
        on_event(ProviderEvent::Done)?;
        Ok(())
    }
}

struct ParentSubagentMixedToolProvider {
    requests: Mutex<Vec<ProviderRequest>>,
}

impl Provider for ParentSubagentMixedToolProvider {
    fn stream(
        &self,
        request: ProviderRequest,
        on_event: &mut dyn FnMut(ProviderEvent) -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        let tool_results = request.tool_results();
        let is_child_prompt = request
            .messages()
            .iter()
            .any(|message| message.content.contains("Subagent g1 task intent"));
        self.requests
            .lock()
            .unwrap()
            .push(request.to_owned_request());
        if tool_results
            .iter()
            .any(|result| result.call_id == "parent_subagents")
        {
            on_event(ProviderEvent::TextDelta("parent done".to_string()))?;
        } else if tool_results
            .iter()
            .any(|result| result.call_id == "child_read")
        {
            on_event(ProviderEvent::TextDelta(" child done".to_string()))?;
        } else if is_child_prompt {
            on_event(ProviderEvent::TextDelta("child will read".to_string()))?;
            on_event(ProviderEvent::ToolCall(ToolCall {
                id: "child_read".to_string(),
                name: "read".to_string(),
                arguments: json!({"path":"file.txt"}),
            }))?;
        } else {
            on_event(ProviderEvent::ToolCall(ToolCall {
                id: "parent_subagents".to_string(),
                name: "parallel_subagents".to_string(),
                arguments: json!({"tasks":[{"intent":"child intent"}],"concurrency":1}),
            }))?;
        }
        on_event(ProviderEvent::Done)?;
        Ok(())
    }
}

struct ParentSubagentHookFailureProvider {
    requests: Mutex<Vec<ProviderRequest>>,
}

impl ParentSubagentHookFailureProvider {
    fn requests(&self) -> Vec<ProviderRequest> {
        self.requests.lock().unwrap().clone()
    }
}

impl Provider for ParentSubagentHookFailureProvider {
    fn stream(
        &self,
        request: ProviderRequest,
        on_event: &mut dyn FnMut(ProviderEvent) -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        let is_tool_continuation = !request.tool_results().is_empty();
        let is_child = request
            .messages()
            .last()
            .is_some_and(|message| message.content.contains("Subagent g1 task intent"));
        self.requests
            .lock()
            .unwrap()
            .push(request.to_owned_request());
        if is_tool_continuation {
            on_event(ProviderEvent::TextDelta("parent done".to_string()))?;
        } else if is_child {
            on_event(ProviderEvent::ToolCall(ToolCall {
                id: "child_write".to_string(),
                name: "write".to_string(),
                arguments: json!({"path":"child.txt","content":"child write"}),
            }))?;
        } else {
            on_event(ProviderEvent::ToolCall(ToolCall {
                id: "parent_subagents".to_string(),
                name: "parallel_subagents".to_string(),
                arguments: json!({"tasks":[{"intent":"child hook fail"}],"concurrency":1}),
            }))?;
        }
        on_event(ProviderEvent::Done)?;
        Ok(())
    }
}

struct SessionBreakingProvider {
    session_path: std::path::PathBuf,
}

impl Provider for SessionBreakingProvider {
    fn stream(
        &self,
        request: ProviderRequest,
        on_event: &mut dyn FnMut(ProviderEvent) -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        let _ = request;
        if self.session_path.exists() {
            std::fs::remove_file(&self.session_path)?;
        }
        std::fs::create_dir(&self.session_path)?;
        on_event(ProviderEvent::TextDelta("still runs".to_string()))?;
        on_event(ProviderEvent::Done)?;
        Ok(())
    }
}

impl Provider for FailingProvider {
    fn stream(
        &self,
        _request: ProviderRequest,
        on_event: &mut dyn FnMut(ProviderEvent) -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        for event in self.events.clone() {
            on_event(event)?;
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

fn herdr_statuses(lines: &Arc<Mutex<Vec<String>>>) -> Vec<(String, String, String)> {
    lines
        .lock()
        .unwrap()
        .iter()
        .map(|line| {
            let value: serde_json::Value = serde_json::from_str(line).unwrap();
            (
                value["params"]["state"].as_str().unwrap().to_string(),
                value["params"]["custom_status"]
                    .as_str()
                    .unwrap()
                    .to_string(),
                value["params"]["message"].as_str().unwrap().to_string(),
            )
        })
        .collect()
}

#[test]
fn print_mode_joins_title_generation_before_returning() {
    let completed = Arc::new(AtomicBool::new(false));
    let completed_for_thread = Arc::clone(&completed);
    let mut handle = Some(std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(20));
        completed_for_thread.store(true, Ordering::SeqCst);
    }));

    finish_title_generation_for_mode(&mut handle, InvocationMode::Print);

    assert!(completed.load(Ordering::SeqCst));
    assert!(handle.is_none());
}

#[test]
fn print_mode_title_guard_joins_on_error_path_drop() {
    let completed = Arc::new(AtomicBool::new(false));
    let completed_for_thread = Arc::clone(&completed);
    let handle = Some(std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(20));
        completed_for_thread.store(true, Ordering::SeqCst);
    }));

    {
        let _guard =
            TitleGenerationGuard::new(handle, InvocationMode::Print, AgentCancellation::default());
    }

    assert!(completed.load(Ordering::SeqCst));
}

#[test]
fn print_mode_title_guard_skips_join_when_canceled() {
    let completed = Arc::new(AtomicBool::new(false));
    let completed_for_thread = Arc::clone(&completed);
    let cancel = Arc::new(AtomicBool::new(true));
    let (sender, receiver) = std::sync::mpsc::channel();
    let handle = Some(std::thread::spawn(move || {
        receiver.recv().unwrap();
        completed_for_thread.store(true, Ordering::SeqCst);
    }));

    {
        let _guard = TitleGenerationGuard::new(
            handle,
            InvocationMode::Print,
            AgentCancellation::new(cancel),
        );
    }

    assert!(!completed.load(Ordering::SeqCst));
    sender.send(()).unwrap();
    while !completed.load(Ordering::SeqCst) {
        std::thread::yield_now();
    }
}

#[test]
fn shell_mode_leaves_active_title_generation_non_blocking() {
    let completed = Arc::new(AtomicBool::new(false));
    let completed_for_thread = Arc::clone(&completed);
    let (sender, receiver) = std::sync::mpsc::channel();
    let mut handle = Some(std::thread::spawn(move || {
        receiver.recv().unwrap();
        completed_for_thread.store(true, Ordering::SeqCst);
    }));

    finish_title_generation_for_mode(&mut handle, InvocationMode::Shell);

    assert!(!completed.load(Ordering::SeqCst));
    let handle = handle.take().unwrap();
    sender.send(()).unwrap();
    handle.join().unwrap();
}

#[test]
fn shell_mode_joins_already_finished_title_generation() {
    let mut handle = Some(std::thread::spawn(|| {}));
    while !handle.as_ref().unwrap().is_finished() {
        std::thread::yield_now();
    }

    finish_title_generation_for_mode(&mut handle, InvocationMode::Shell);

    assert!(handle.is_none());
}

#[test]
fn herdr_primary_lifecycle_reports_thinking_tool_done_in_order() {
    let temp = tempfile::TempDir::new().unwrap();
    std::fs::write(temp.path().join("file.txt"), "file text").unwrap();
    let provider = ScriptedProvider::new(vec![
        vec![read_call("herdr_read"), ProviderEvent::Done],
        vec![
            ProviderEvent::TextDelta("done".to_string()),
            ProviderEvent::Done,
        ],
    ]);
    let tools = ToolRuntime::new(temp.path()).unwrap();
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
    let (reporter, lines) = crate::herdr::HerdrReporter::new_for_test();

    agent
        .run_print_with_tools_streaming_output_cancellable(
            &provider,
            AgentRunRequest {
                prompt: "read file",
                tools: Some(&tools),
                hooks: None,
                session: None,
                cwd: temp.path(),
                output_sink: None,
                cancellation: AgentCancellation::default(),
                session_title_job: None,
                semantic_progress_timeout: None,
                invocation_mode: InvocationMode::Print,
                agent_id: None,
                herdr_reporter: Some(reporter),
            },
        )
        .unwrap();

    assert_eq!(
        herdr_statuses(&lines),
        vec![
            (
                "working".to_string(),
                "thinking".to_string(),
                "magi-code: thinking".to_string(),
            ),
            (
                "working".to_string(),
                "tool".to_string(),
                "magi-code: running read".to_string(),
            ),
            (
                "idle".to_string(),
                "done".to_string(),
                "magi-code: done".to_string(),
            ),
        ]
    );
}

#[test]
fn herdr_subagent_invocation_reports_nothing_even_with_parent_reporter() {
    let temp = tempfile::TempDir::new().unwrap();
    let provider = ScriptedProvider::new(vec![vec![
        ProviderEvent::TextDelta("child done".to_string()),
        ProviderEvent::Done,
    ]]);
    let tools = ToolRuntime::new(temp.path()).unwrap();
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
    let (reporter, lines) = crate::herdr::HerdrReporter::new_for_test();

    agent
        .run_print_with_tools_streaming_output_cancellable(
            &provider,
            AgentRunRequest {
                prompt: "child task",
                tools: Some(&tools),
                hooks: None,
                session: None,
                cwd: temp.path(),
                output_sink: None,
                cancellation: AgentCancellation::default(),
                session_title_job: None,
                semantic_progress_timeout: None,
                invocation_mode: InvocationMode::Subagent,
                agent_id: None,
                herdr_reporter: Some(reporter),
            },
        )
        .unwrap();

    assert!(lines.lock().unwrap().is_empty());
}

fn expected_prompt_cache_key_for_session_id(session_id: &str) -> String {
    use sha2::{Digest, Sha256};

    let digest = Sha256::digest(session_id.as_bytes());
    format!("magi-code-session-{digest:x}")
        .chars()
        .take("magi-code-session-".len() + 32)
        .collect()
}

#[test]
fn agent_prompt_cache_key_session_requests_reuse_bounded_hash() {
    let temp = tempfile::TempDir::new().unwrap();
    std::fs::write(temp.path().join("file.txt"), "file text").unwrap();
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    let provider = ScriptedProvider::new(vec![
        vec![read_call("cache_read"), ProviderEvent::Done],
        vec![
            ProviderEvent::TextDelta("done".to_string()),
            ProviderEvent::Done,
        ],
    ]);
    let tools = ToolRuntime::new(temp.path()).unwrap();
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());

    agent
        .run_print_with_tools_streaming_output(
            &provider,
            "read file",
            Some(&tools),
            Some(&session),
            temp.path(),
            None,
        )
        .unwrap();

    let requests = provider.requests();
    let expected = expected_prompt_cache_key_for_session_id(session.id());
    assert_eq!(requests.len(), 2);
    assert_eq!(expected.len(), "magi-code-session-".len() + 32);
    assert!(expected.starts_with("magi-code-session-"));
    assert!(!expected.contains(session.id()));
    assert_eq!(requests[0].prompt_cache_key(), Some(expected.as_str()));
    assert_eq!(requests[1].prompt_cache_key(), Some(expected.as_str()));
}

#[test]
fn agent_prompt_cache_key_sessionless_requests_omit_key() {
    let temp = tempfile::TempDir::new().unwrap();
    let provider = ScriptedProvider::new(vec![vec![
        ProviderEvent::TextDelta("done".to_string()),
        ProviderEvent::Done,
    ]]);
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());

    agent
        .run_print_with_tools_streaming_output(&provider, "prompt", None, None, temp.path(), None)
        .unwrap();

    let requests = provider.requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].prompt_cache_key(), None);
}

#[test]
fn session_persistence_warning_is_emitted_once_per_run() {
    let temp = tempfile::TempDir::new().unwrap();
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    let provider = SessionBreakingProvider {
        session_path: session.path().to_path_buf(),
    };
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
    let mut sink = CapturingOutputSink::default();

    let output = agent
        .run_print_with_tools_streaming_output(
            &provider,
            "prompt",
            None,
            Some(&session),
            temp.path(),
            Some(&mut sink),
        )
        .unwrap();

    assert_eq!(output.text, "still runs");
    let warnings = sink
        .outputs
        .iter()
        .filter(|event| {
            matches!(
                event,
                OutputEvent::Diagnostic { level, message }
                    if level == "warning"
                        && message.contains("session persistence failed")
                        && message.contains("future resume may be incomplete")
            )
        })
        .count();
    assert_eq!(warnings, 1);
}

#[test]
fn session_replay_read_diagnostics_emit_local_warning_without_provider_leak() {
    let temp = tempfile::TempDir::new().unwrap();
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.open("safe").unwrap();
    let previous_user = SessionEvent::new(
        "user_input",
        session.id().to_string(),
        temp.path().to_path_buf(),
        json!({"text":"previous user text"}),
    );
    let previous_assistant = SessionEvent::new(
        "assistant_output",
        session.id().to_string(),
        temp.path().to_path_buf(),
        json!({"text":"previous assistant text"}),
    );
    std::fs::create_dir_all(session.path().parent().unwrap()).unwrap();
    std::fs::write(
        session.path(),
        format!(
            "{}\n{{\"access_token\":\"MALFORMED_LEAK_MARKER\",\n{}\n{{\"event_type\":\"truncated\"\n",
            serde_json::to_string(&previous_user).unwrap(),
            serde_json::to_string(&previous_assistant).unwrap()
        ),
    )
    .unwrap();
    let provider = ScriptedProvider::new(vec![vec![
        ProviderEvent::TextDelta("done".to_string()),
        ProviderEvent::Done,
    ]]);
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
    let mut sink = CapturingOutputSink::default();

    agent
        .run_print_with_tools_streaming_output(
            &provider,
            "current prompt",
            None,
            Some(&session),
            temp.path(),
            Some(&mut sink),
        )
        .unwrap();

    let requests = provider.requests();
    assert_eq!(requests.len(), 1);
    let request_debug = format!("{:?}", requests[0]);
    assert!(request_debug.contains("previous user text"));
    assert!(request_debug.contains("previous assistant text"));
    assert!(request_debug.contains("current prompt"));
    let diagnostic_messages = sink
        .outputs
        .iter()
        .filter_map(|event| match event {
            OutputEvent::Diagnostic { level, message } if level == "warning" => {
                Some(message.as_str())
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    assert!(
        diagnostic_messages
            .iter()
            .any(|message| message.contains("session replay") && message.contains("2"))
    );
    for forbidden in [
        "MALFORMED_LEAK_MARKER",
        "failed to parse",
        "line 2",
        "line 4",
        "session replay",
    ] {
        assert!(
            !request_debug.contains(forbidden),
            "request leaked {forbidden}"
        );
    }
}

#[test]
fn optimization_harness_executes_large_synthetic_tool_set_before_continuation() {
    // Large count is fixture data for optimization measurement, not a runtime ceiling.
    let temp = tempfile::TempDir::new().unwrap();
    std::fs::write(temp.path().join("file.txt"), "file text").unwrap();
    let tool_call_count = 128;
    let first_turn = (0..tool_call_count)
        .map(|index| read_call(&format!("call_{index}")))
        .chain(std::iter::once(ProviderEvent::Done))
        .collect::<Vec<_>>();
    let provider = ScriptedProvider::new(vec![
        first_turn,
        vec![
            ProviderEvent::TextDelta("done".to_string()),
            ProviderEvent::Done,
        ],
    ]);
    let tools = ToolRuntime::new(temp.path()).unwrap();
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());

    let output = agent
        .run_print_with_tools_streaming_output(
            &provider,
            "read many files",
            Some(&tools),
            None,
            temp.path(),
            None,
        )
        .unwrap();
    let requests = provider.requests();

    assert_eq!(output.tool_results.len(), tool_call_count);
    assert!(output.tool_results.iter().all(|result| result.success));
    assert_eq!(requests.len(), 2);
    assert_eq!(requests[1].tool_results().len(), tool_call_count);
    assert!(
        requests[1]
            .tool_results()
            .iter()
            .any(|result| result.call_id == format!("call_{}", tool_call_count - 1))
    );
}

#[test]
fn mixed_text_tool_turn_defers_assistant_complete_until_tools_finish() {
    let temp = tempfile::TempDir::new().unwrap();
    std::fs::write(temp.path().join("file.txt"), "tool text").unwrap();
    let provider = ScriptedProvider::new(vec![
        vec![
            ProviderEvent::TextDelta("I will inspect.".to_string()),
            read_call("call_mixed"),
            ProviderEvent::Done,
        ],
        vec![
            ProviderEvent::TextDelta(" done".to_string()),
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

    assert_eq!(output.text, "I will inspect. done");
    let assistant_delta = sink
        .outputs
        .iter()
        .position(|event| matches!(event, OutputEvent::AssistantDelta { text } if text == "I will inspect."))
        .expect("live assistant delta");
    let tool_started = sink
        .outputs
        .iter()
        .position(|event| matches!(event, OutputEvent::ToolStarted { call, .. } if call.id == "call_mixed"))
        .expect("tool started");
    let tool_result = sink
        .outputs
        .iter()
        .position(|event| matches!(event, OutputEvent::ToolResult { call, .. } if call.id == "call_mixed"))
        .expect("tool result");
    let first_complete = sink
        .outputs
        .iter()
        .position(|event| matches!(event, OutputEvent::AssistantComplete { text } if text == "I will inspect."))
        .expect("mixed-turn assistant complete");

    assert!(assistant_delta < tool_started);
    assert!(tool_started < tool_result);
    assert!(tool_result < first_complete);
}

#[test]
fn post_tool_continuation_no_progress_error_preserves_tool_result_output() {
    let temp = tempfile::TempDir::new().unwrap();
    std::fs::write(temp.path().join("file.txt"), "final tool text").unwrap();
    let provider = PostToolContinuationFailingProvider {
        requests: Mutex::new(Vec::new()),
    };
    let tools = ToolRuntime::new(temp.path()).unwrap();
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
    let mut sink = CapturingOutputSink::default();

    let error = agent
        .run_print_with_tools_streaming_output(
            &provider,
            "read final file",
            Some(&tools),
            None,
            temp.path(),
            Some(&mut sink),
        )
        .unwrap_err()
        .to_string();

    assert!(error.contains("no semantic progress"), "{error}");
    assert!(sink.outputs.iter().any(|event| matches!(
        event,
        OutputEvent::ToolResult { result, .. }
            if result.tool_name == "read" && result.content == "final tool text"
    )));
    let requests = provider.requests();
    assert_eq!(requests.len(), 2);
    assert_eq!(requests[1].tool_results().len(), 1);
    assert_eq!(requests[1].tool_results()[0].call_id, "call_final");
    assert_eq!(requests[1].tool_results()[0].output, "final tool text");
    assert!(requests[1].conversation_items().iter().any(|item| matches!(
        item,
        ProviderConversationItem::ToolResult(result)
            if result.call_id == "call_final" && result.output == "final tool text"
    )));
}

#[test]
fn parallel_subagents_final_result_is_sent_to_parent_continuation() {
    let temp = tempfile::TempDir::new().unwrap();
    let provider = Arc::new(ParentSubagentProvider {
        requests: Mutex::new(Vec::new()),
    });
    let parent_agent = AgentSession::new("model", &[], &SkillDiscovery::default());
    let base_tools = ToolRuntime::new(temp.path()).unwrap();
    let subagent_config = crate::subagents::SubagentRunConfig {
        parent_agent: parent_agent.clone(),
        provider: provider.clone(),
        provider_override: None,
        parent_tools: base_tools.clone(),
        parent_cwd: temp.path().to_path_buf(),
        cancellation: AgentCancellation::default(),
        profiles: Default::default(),
        subagent_profiles_prompt: None,
        sessions_root: None,
        depth: 0,
        parent_activity_id: None,
        activity_sender: None,
        inherited_hooks: None,
    };
    let tools = base_tools.with_parallel_subagents(move |arguments, context| {
        let mut config = subagent_config.clone();
        config.parent_activity_id = context.parent_activity_id;
        config.activity_sender = context.activity_sender;
        crate::subagents::dispatch_parallel_subagents(arguments, config)
    });

    parent_agent
        .run_print_with_tools_streaming_output(
            provider.as_ref(),
            "run subagent",
            Some(&tools),
            None,
            temp.path(),
            None,
        )
        .unwrap();

    let requests = provider.requests();
    let parent_continuation = requests
        .iter()
        .find(|request| {
            request
                .tool_results()
                .iter()
                .any(|result| result.call_id == "parent_subagents")
        })
        .expect("parent continuation with parallel_subagents result");
    let parent_tool_results = parent_continuation.tool_results();
    let result = parent_tool_results
        .iter()
        .find(|result| result.call_id == "parent_subagents")
        .unwrap();
    assert_eq!(result.tool_name, "parallel_subagents");
    assert!(
        result.output.contains("child raw output"),
        "{}",
        result.output
    );
    for display_only in ["--- TOOL START", "STATUS:", "TASK_COUNT:"] {
        assert!(
            !result.output.contains(display_only),
            "{display_only} leaked"
        );
    }
}

#[test]
fn subagent_activity_finishes_tools_before_assistant_finished() {
    let temp = tempfile::TempDir::new().unwrap();
    std::fs::write(temp.path().join("file.txt"), "child file text").unwrap();
    let provider = Arc::new(ParentSubagentMixedToolProvider {
        requests: Mutex::new(Vec::new()),
    });
    let parent_agent = AgentSession::new("model", &[], &SkillDiscovery::default());
    let base_tools = ToolRuntime::new(temp.path()).unwrap();
    let subagent_config = crate::subagents::SubagentRunConfig {
        parent_agent: parent_agent.clone(),
        provider: provider.clone(),
        provider_override: None,
        parent_tools: base_tools.clone(),
        parent_cwd: temp.path().to_path_buf(),
        cancellation: AgentCancellation::default(),
        profiles: Default::default(),
        subagent_profiles_prompt: None,
        sessions_root: None,
        depth: 0,
        parent_activity_id: None,
        activity_sender: None,
        inherited_hooks: None,
    };
    let tools = base_tools.with_parallel_subagents(move |arguments, context| {
        let mut config = subagent_config.clone();
        config.parent_activity_id = context.parent_activity_id;
        config.activity_sender = context.activity_sender;
        crate::subagents::dispatch_parallel_subagents(arguments, config)
    });
    let mut sink = ProbeActivitySink::new(|_| {});

    parent_agent
        .run_print_with_tools_streaming_output(
            provider.as_ref(),
            "run subagent",
            Some(&tools),
            None,
            temp.path(),
            Some(&mut sink),
        )
        .unwrap();

    let events = sink.sender_events.lock().unwrap();
    let assistant_started = events
        .iter()
        .position(|event| {
            matches!(
                event,
                ActivityEvent::Started {
                    kind: ActivityKind::Assistant,
                    ..
                }
            )
        })
        .expect("assistant started");
    let assistant_delta = events
        .iter()
        .position(|event| matches!(event, ActivityEvent::Delta { preview, .. } if preview == "child will read"))
        .expect("assistant delta");
    let tool_preview = events
        .iter()
        .position(|event| matches!(event, ActivityEvent::FinalPreview { id, .. } if id.as_str().contains("child_read")))
        .expect("child tool final preview");
    let tool_finished = events
        .iter()
        .position(|event| matches!(event, ActivityEvent::Finished { id, .. } if id.as_str().contains("child_read")))
        .expect("child tool finished");
    let assistant_finished = events
        .iter()
        .position(|event| matches!(event, ActivityEvent::Finished { id, .. } if id.as_str().ends_with("/assistant")))
        .expect("assistant finished");

    assert!(assistant_started < assistant_delta);
    assert!(assistant_delta < tool_preview);
    assert!(tool_finished < assistant_finished);
    assert!(tool_preview < assistant_finished);
}

#[cfg(unix)]
#[test]
fn agent_run_request_invocation_mode_reaches_hook_payload() {
    for (mode, expected) in [
        (InvocationMode::Print, "print"),
        (InvocationMode::Shell, "shell"),
        (InvocationMode::MissionControl, "mission_control"),
    ] {
        let temp = tempfile::TempDir::new().unwrap();
        let provider = ScriptedProvider::new(vec![
            vec![
                write_call("write_1", "file.txt", "content"),
                ProviderEvent::Done,
            ],
            vec![
                ProviderEvent::TextDelta("done".to_string()),
                ProviderEvent::Done,
            ],
        ]);
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
        let tools = ToolRuntime::new(temp.path()).unwrap();
        let hooks = HookRuntime::new(
            temp.path(),
            crate::config::HookSettings {
                enabled: true,
                before_tool: vec![crate::config::HookDefinition {
                    label: Some("capture".into()),
                    command: "cat > hook.json".into(),
                    include_tools: vec!["write".into()],
                    ..crate::config::HookDefinition::default()
                }],
                ..crate::config::HookSettings::default()
            },
            true,
        )
        .unwrap();
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        let mut sink = CapturingOutputSink::default();

        agent
            .run_print_with_tools_streaming_output_cancellable(
                &provider,
                AgentRunRequest {
                    prompt: "write file",
                    tools: Some(&tools),
                    hooks: Some(&hooks),
                    session: Some(&session),
                    cwd: temp.path(),
                    output_sink: Some(&mut sink),
                    cancellation: AgentCancellation::default(),
                    session_title_job: None,
                    semantic_progress_timeout: None,
                    invocation_mode: mode,
                    agent_id: Some("agent-main".to_string()),
                    herdr_reporter: None,
                },
            )
            .unwrap();

        let payload: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(temp.path().join("hook.json")).unwrap())
                .unwrap();
        assert_eq!(payload["context"]["invocation_mode"], expected);
        assert_eq!(payload["context"]["subagent"], false);
        assert_eq!(payload["context"]["agent_id"], "agent-main");
        assert_eq!(payload["context"]["session_id"], session.id());
        assert_eq!(
            payload["context"]["session_path"],
            session.path().display().to_string()
        );
        assert_eq!(payload["context"]["turn_id"], "turn-0");
        assert!(
            payload["context"]["message_id"]
                .as_str()
                .unwrap()
                .contains("write_1")
        );
    }
}

#[test]
fn top_level_prompt_context_injections_reach_provider_and_session() {
    let temp = tempfile::TempDir::new().unwrap();
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    let provider = ScriptedProvider::new(vec![vec![ProviderEvent::Done]]);
    let tools = ToolRuntime::new(temp.path()).unwrap();
    let agent = AgentSession::from_system_prompt(
        String::new(),
        AgentSessionConfig::for_model("model").with_context_budget(ContextBudget {
            enabled: false,
            ..ContextBudget::default()
        }),
    );

    agent
        .run_print_with_tools_streaming_output_cancellable(
            &provider,
            AgentRunRequest {
                prompt: "inspect #git-status",
                tools: Some(&tools),
                hooks: None,
                session: Some(&session),
                cwd: temp.path(),
                output_sink: None,
                cancellation: AgentCancellation::default(),
                session_title_job: None,
                semantic_progress_timeout: None,
                invocation_mode: crate::output::InvocationMode::Print,
                agent_id: None,
                herdr_reporter: None,
            },
        )
        .unwrap();

    let requests = provider.requests();
    let messages = requests[0].messages();
    let prompt = &messages.last().unwrap().content;
    assert!(prompt.starts_with("inspect #git-status\n\n<context_injections>"));
    assert!(prompt.contains("name=\"git-status\""));
    assert!(prompt.contains("command=\"git status\""));
    assert!(prompt.contains("success=\"false\""));
    let events = session.read_events().unwrap();
    assert_eq!(events[0].event_type, "user_input");
    assert_eq!(events[0].payload["text"], *prompt);
}

#[test]
fn subagent_invocation_does_not_expand_hash_context_tags() {
    let temp = tempfile::TempDir::new().unwrap();
    let provider = ScriptedProvider::new(vec![vec![ProviderEvent::Done]]);
    let tools = ToolRuntime::new(temp.path()).unwrap();
    let agent = AgentSession::from_system_prompt(
        String::new(),
        AgentSessionConfig::for_model("model").with_context_budget(ContextBudget {
            enabled: false,
            ..ContextBudget::default()
        }),
    );

    agent
        .run_print_with_tools_streaming_output_cancellable(
            &provider,
            AgentRunRequest {
                prompt: "child sees #git-status",
                tools: Some(&tools),
                hooks: None,
                session: None,
                cwd: temp.path(),
                output_sink: None,
                cancellation: AgentCancellation::default(),
                session_title_job: None,
                semantic_progress_timeout: None,
                invocation_mode: crate::output::InvocationMode::Subagent,
                agent_id: None,
                herdr_reporter: None,
            },
        )
        .unwrap();

    let requests = provider.requests();
    assert_eq!(
        requests[0].messages().last().unwrap().content,
        "child sees #git-status"
    );
}

#[test]
fn context_budget_checks_effective_injected_prompt() {
    let temp = tempfile::TempDir::new().unwrap();
    let provider = ScriptedProvider::new(vec![vec![ProviderEvent::Done]]);
    let tools = ToolRuntime::new(temp.path()).unwrap();
    let agent = AgentSession::from_system_prompt(
        String::new(),
        AgentSessionConfig::for_model("model").with_context_budget(ContextBudget {
            enabled: true,
            max_tokens: 10,
            reserve_tokens: 0,
            keep_recent_tokens: 0,
        }),
    );

    let error = agent
        .run_print_with_tools_streaming_output_cancellable(
            &provider,
            AgentRunRequest {
                prompt: "#git-status",
                tools: Some(&tools),
                hooks: None,
                session: None,
                cwd: temp.path(),
                output_sink: None,
                cancellation: AgentCancellation::default(),
                session_title_job: None,
                semantic_progress_timeout: None,
                invocation_mode: crate::output::InvocationMode::Shell,
                agent_id: None,
                herdr_reporter: None,
            },
        )
        .unwrap_err()
        .to_string();

    assert!(error.contains("exceeding threshold 10 tokens"), "{error}");
    assert!(provider.requests().is_empty());
}

#[cfg(unix)]
#[test]
fn inherited_child_hook_failure_is_sanitized_in_parent_provider_continuation() {
    let temp = tempfile::TempDir::new().unwrap();
    let provider = Arc::new(ParentSubagentHookFailureProvider {
        requests: Mutex::new(Vec::new()),
    });
    let parent_agent = AgentSession::new("model", &[], &SkillDiscovery::default());
    let base_tools = ToolRuntime::new(temp.path()).unwrap();
    let hooks = HookRuntime::new(
        temp.path(),
        crate::config::HookSettings {
            enabled: true,
            before_tool: vec![crate::config::HookDefinition {
                label: Some("PARENT_PROVIDER_LEAK_MARKER".into()),
                command: "printf CHILD_STDOUT_PROVIDER_POISON; printf CHILD_STDERR_PROVIDER_POISON >&2; exit 7".into(),
                failure_policy: Some(crate::config::HookFailurePolicy::Fail),
                include_tools: vec!["write".into()],
                ..crate::config::HookDefinition::default()
            }],
            ..crate::config::HookSettings::default()
        },
        true,
    )
    .unwrap();
    let subagent_config = crate::subagents::SubagentRunConfig {
        parent_agent: parent_agent.clone(),
        provider: provider.clone(),
        provider_override: None,
        parent_tools: base_tools.clone(),
        parent_cwd: temp.path().to_path_buf(),
        cancellation: AgentCancellation::default(),
        profiles: Default::default(),
        subagent_profiles_prompt: None,
        sessions_root: Some(temp.path().join("sessions")),
        depth: 0,
        parent_activity_id: None,
        activity_sender: None,
        inherited_hooks: Some(hooks),
    };
    let tools = base_tools.with_parallel_subagents(move |arguments, context| {
        let mut config = subagent_config.clone();
        config.parent_activity_id = context.parent_activity_id;
        config.activity_sender = context.activity_sender;
        crate::subagents::dispatch_parallel_subagents(arguments, config)
    });

    parent_agent
        .run_print_with_tools_streaming_output(
            provider.as_ref(),
            "run subagent",
            Some(&tools),
            None,
            temp.path(),
            None,
        )
        .unwrap();

    let requests = provider.requests();
    let parent_continuation = requests
        .iter()
        .find(|request| {
            request
                .tool_results()
                .iter()
                .any(|result| result.call_id == "parent_subagents")
        })
        .expect("parent continuation with parallel_subagents result");
    let result = parent_continuation
        .tool_results()
        .into_iter()
        .find(|result| result.call_id == "parent_subagents")
        .unwrap();
    assert!(
        result
            .output
            .contains("child subagent stopped by local hook policy"),
        "{}",
        result.output
    );
    for marker in [
        "PARENT_PROVIDER_LEAK_MARKER",
        "CHILD_STDOUT_PROVIDER_POISON",
        "CHILD_STDERR_PROVIDER_POISON",
        "hook_lifecycle",
        "hook_diagnostic",
    ] {
        assert!(
            !result.output.contains(marker),
            "{marker} leaked: {}",
            result.output
        );
        assert!(
            !format!("{parent_continuation:?}").contains(marker),
            "{marker} leaked in request"
        );
    }
}

fn write_call(id: &str, path: &str, content: &str) -> ProviderEvent {
    ProviderEvent::ToolCall(ToolCall {
        id: id.to_string(),
        name: "write".to_string(),
        arguments: json!({"path": path, "content": content}),
    })
}

fn bash_call(id: &str, command: &str) -> ProviderEvent {
    ProviderEvent::ToolCall(ToolCall {
        id: id.to_string(),
        name: "bash".to_string(),
        arguments: json!({"command": command}),
    })
}

fn edit_call(id: &str, path: &str, old_text: &str, new_text: &str) -> ProviderEvent {
    ProviderEvent::ToolCall(ToolCall {
        id: id.to_string(),
        name: "edit".to_string(),
        arguments: json!({"path": path, "edits": [{"oldText": old_text, "newText": new_text}]}),
    })
}

#[test]
fn tool_output_compression_changes_provider_output_only() {
    let temp = tempfile::TempDir::new().unwrap();
    std::fs::write(temp.path().join("before.txt"), "before\n").unwrap();
    std::fs::write(temp.path().join("after.txt"), "RAW_PROVIDER_POISON\n").unwrap();
    let provider = ScriptedProvider::new(vec![
        vec![bash_call(
            "call_diff",
            "git diff --no-index before.txt after.txt",
        )],
        vec![ProviderEvent::Done],
    ]);
    let tools = ToolRuntime::new_with_settings(
        temp.path(),
        crate::tools::ToolSettings {
            output_compression: crate::tools::ToolOutputCompressionSettings { enabled: true },
            ..crate::tools::ToolSettings::default()
        },
    )
    .unwrap();
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
    let mut sink = CapturingOutputSink::default();

    let output = agent
        .run_print_with_tools_streaming_output_cancellable(
            &provider,
            AgentRunRequest {
                prompt: "diff files",
                tools: Some(&tools),
                hooks: None,
                session: None,
                cwd: temp.path(),
                output_sink: Some(&mut sink),
                cancellation: AgentCancellation::default(),
                session_title_job: None,
                semantic_progress_timeout: None,
                invocation_mode: crate::output::InvocationMode::Print,
                agent_id: None,
                herdr_reporter: None,
            },
        )
        .unwrap();

    assert_eq!(output.tool_results.len(), 1);
    assert!(
        output.tool_results[0]
            .content
            .contains("RAW_PROVIDER_POISON")
    );
    assert!(
        sink.blocks
            .iter()
            .any(|block| block.contains("RAW_PROVIDER_POISON"))
    );
    let requests = provider.requests();
    assert_eq!(requests[1].tool_results().len(), 1);
    let provider_output = &requests[1].tool_results()[0].output;
    assert!(provider_output.contains("[tool_output_compression]"));
    assert!(provider_output.contains("rule: bash.git_diff"));
    assert!(!provider_output.contains("RAW_PROVIDER_POISON"));
}

#[test]
fn cancellation_before_start_skips_provider_request() {
    let provider = ScriptedProvider::new(vec![vec![ProviderEvent::Done]]);
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
    let cancel = Arc::new(AtomicBool::new(true));

    let error = agent
        .run_print_with_tools_streaming_output_cancellable(
            &provider,
            AgentRunRequest {
                prompt: "say hi",
                tools: None,
                hooks: None,
                session: None,
                cwd: Path::new("."),
                output_sink: None,
                cancellation: AgentCancellation::new(cancel),
                session_title_job: None,
                semantic_progress_timeout: None,
                invocation_mode: crate::output::InvocationMode::Print,
                agent_id: None,
                herdr_reporter: None,
            },
        )
        .unwrap_err();

    assert!(is_run_canceled(&error));
    assert!(provider.requests().is_empty());
}

#[test]
fn cancellation_during_provider_callback_stops_before_tool_dispatch() {
    let temp = tempfile::TempDir::new().unwrap();
    std::fs::write(temp.path().join("file.txt"), "secret").unwrap();
    let cancel = Arc::new(AtomicBool::new(false));
    let provider = CancelingProvider::new(Arc::clone(&cancel));
    let tools = ToolRuntime::new(temp.path()).unwrap();
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
    let mut sink = CapturingOutputSink::default();

    let error = agent
        .run_print_with_tools_streaming_output_cancellable(
            &provider,
            AgentRunRequest {
                prompt: "read file",
                tools: Some(&tools),
                hooks: None,
                session: None,
                cwd: temp.path(),
                output_sink: Some(&mut sink),
                cancellation: AgentCancellation::new(cancel),
                session_title_job: None,
                semantic_progress_timeout: None,
                invocation_mode: crate::output::InvocationMode::Print,
                agent_id: None,
                herdr_reporter: None,
            },
        )
        .unwrap_err();

    assert!(is_run_canceled(&error));
    assert!(sink.blocks.is_empty());
    assert!(sink.outputs.iter().all(|event| !matches!(
        event,
        OutputEvent::ToolStarted { .. } | OutputEvent::ToolResult { .. }
    )));
}

#[test]
fn cancellation_during_provider_callback_stops_active_stream_promptly() {
    let cancel = Arc::new(AtomicBool::new(false));
    let provider = ActiveCancelingProvider::new(Arc::clone(&cancel), 100);
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());

    let error = agent
        .run_print_with_tools_streaming_output_cancellable(
            &provider,
            AgentRunRequest {
                prompt: "stream forever",
                tools: None,
                hooks: None,
                session: None,
                cwd: Path::new("."),
                output_sink: None,
                cancellation: AgentCancellation::new(cancel),
                session_title_job: None,
                semantic_progress_timeout: None,
                invocation_mode: crate::output::InvocationMode::Print,
                agent_id: None,
                herdr_reporter: None,
            },
        )
        .unwrap_err();

    assert!(is_run_canceled(&error));
    assert!(
        provider.sent_events() < 100,
        "provider should stop when cancellation is observed instead of draining the script"
    );
}

#[test]
fn cancellation_after_text_delta_flushes_pending_assistant_chunk_to_session() {
    let temp = tempfile::TempDir::new().unwrap();
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    let cancel = Arc::new(AtomicBool::new(false));
    let provider = ActiveCancelingProvider::new(Arc::clone(&cancel), 100);
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());

    let error = agent
        .run_print_with_tools_streaming_output_cancellable(
            &provider,
            AgentRunRequest {
                prompt: "stream forever",
                tools: None,
                hooks: None,
                session: Some(&session),
                cwd: temp.path(),
                output_sink: None,
                cancellation: AgentCancellation::new(cancel),
                session_title_job: None,
                semantic_progress_timeout: None,
                invocation_mode: crate::output::InvocationMode::Print,
                agent_id: None,
                herdr_reporter: None,
            },
        )
        .unwrap_err();

    assert!(is_run_canceled(&error));
    assert_eq!(
        assistant_chunk_text(&session.read_events().unwrap()),
        "chunk-0"
    );
    assert!(
        session
            .read_events()
            .unwrap()
            .iter()
            .all(|event| event.event_type != "assistant_output")
    );
}

#[cfg(unix)]
#[test]
fn hooks_warn_continue_and_do_not_change_provider_tool_output() {
    let temp = tempfile::TempDir::new().unwrap();
    std::fs::write(temp.path().join("file.txt"), "hello").unwrap();
    let provider = ScriptedProvider::new(vec![
        vec![read_call("call_1"), ProviderEvent::Done],
        vec![ProviderEvent::Done],
    ]);
    let tools = ToolRuntime::new(temp.path()).unwrap();
    let hooks = HookRuntime::new(
        temp.path(),
        crate::config::HookSettings {
            enabled: true,
            before_tool: vec![crate::config::HookDefinition {
                label: Some("noisy".into()),
                command: "printf hook-secret; exit 7".into(),
                failure_policy: Some(crate::config::HookFailurePolicy::Warn),
                ..crate::config::HookDefinition::default()
            }],
            ..crate::config::HookSettings::default()
        },
        true,
    )
    .unwrap();
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
    let mut sink = CapturingOutputSink::default();

    agent
        .run_print_with_tools_streaming_output_inner(
            &provider,
            AgentRunRequest {
                prompt: "read file",
                tools: Some(&tools),
                hooks: Some(&hooks),
                session: None,
                cwd: temp.path(),
                output_sink: Some(&mut sink),
                cancellation: AgentCancellation::default(),
                session_title_job: None,
                semantic_progress_timeout: None,
                invocation_mode: crate::output::InvocationMode::Print,
                agent_id: None,
                herdr_reporter: None,
            },
        )
        .unwrap();

    let requests = provider.requests();
    assert_eq!(requests[1].tool_results()[0].output, "hello");
    assert!(!format!("{:?}", requests[1]).contains("hook-secret"));
    assert!(
        sink.outputs
            .iter()
            .any(|event| matches!(event, OutputEvent::HookDiagnostic { .. }))
    );
}

#[cfg(unix)]
#[test]
fn before_hook_block_prevents_target_tool_dispatch() {
    let temp = tempfile::TempDir::new().unwrap();
    let target = temp.path().join("blocked.txt");
    let provider = ScriptedProvider::new(vec![
        vec![
            write_call("call_write", "blocked.txt", "should-not-write"),
            ProviderEvent::Done,
        ],
        vec![ProviderEvent::Done],
    ]);
    let tools = ToolRuntime::new(temp.path()).unwrap();
    let hooks = HookRuntime::new(
        temp.path(),
        crate::config::HookSettings {
            enabled: true,
            before_tool: vec![crate::config::HookDefinition {
                label: Some("gate".into()),
                command: "exit 9".into(),
                failure_policy: Some(crate::config::HookFailurePolicy::Block),
                ..crate::config::HookDefinition::default()
            }],
            ..crate::config::HookSettings::default()
        },
        true,
    )
    .unwrap();
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());

    agent
        .run_print_with_tools_streaming_output_inner(
            &provider,
            AgentRunRequest {
                prompt: "write file",
                tools: Some(&tools),
                hooks: Some(&hooks),
                session: None,
                cwd: temp.path(),
                output_sink: None,
                cancellation: AgentCancellation::default(),
                session_title_job: None,
                semantic_progress_timeout: None,
                invocation_mode: crate::output::InvocationMode::Print,
                agent_id: None,
                herdr_reporter: None,
            },
        )
        .unwrap();

    assert!(!target.exists());
    let requests = provider.requests();
    assert!(
        requests[1].tool_results()[0]
            .output
            .contains("blocked by local before_tool hook policy")
    );
    assert!(!requests[1].tool_results()[0].output.contains("exit 9"));
}

#[cfg(unix)]
#[test]
fn visible_hook_lifecycle_activity_orders_around_target_dispatch() {
    let temp = tempfile::TempDir::new().unwrap();
    let before_marker = temp.path().join("before_hook_started");
    let after_observed = temp.path().join("after_observed_tool_done");
    let before_marker_for_probe = before_marker.clone();
    let after_observed_for_probe = after_observed.clone();
    let temp_for_probe = temp.path().to_path_buf();
    let mut sink = ProbeActivitySink::new(move |event| {
        if let ActivityEvent::Started {
            kind: ActivityKind::Hook,
            metadata,
            ..
        } = event
        {
            let phase = metadata
                .fields
                .iter()
                .find_map(|(key, value)| (key == "phase").then_some(value.as_str()));
            if phase == Some("before_tool") {
                std::fs::write(&before_marker_for_probe, "started").unwrap();
            }
            if phase == Some("after_tool") && temp_for_probe.join("tool_done").exists() {
                std::fs::write(&after_observed_for_probe, "started after tool").unwrap();
            }
        }
    });
    let provider = ScriptedProvider::new(vec![
        vec![
            bash_call(
                "call_bash",
                "cat before_hook_started > dispatch_saw_before_event; printf done > tool_done",
            ),
            ProviderEvent::Done,
        ],
        vec![ProviderEvent::Done],
    ]);
    let tools = ToolRuntime::new(temp.path()).unwrap();
    let hooks = HookRuntime::new(
        temp.path(),
        crate::config::HookSettings {
            enabled: true,
            show_in_tui: true,
            before_tool: vec![crate::config::HookDefinition {
                label: Some("before-visible".into()),
                command: "true".into(),
                ..crate::config::HookDefinition::default()
            }],
            after_tool: vec![crate::config::HookDefinition {
                label: Some("after-visible".into()),
                command: "true".into(),
                ..crate::config::HookDefinition::default()
            }],
            ..crate::config::HookSettings::default()
        },
        true,
    )
    .unwrap();
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());

    agent
        .run_print_with_tools_streaming_output_inner(
            &provider,
            AgentRunRequest {
                prompt: "run bash",
                tools: Some(&tools),
                hooks: Some(&hooks),
                session: None,
                cwd: temp.path(),
                output_sink: Some(&mut sink),
                cancellation: AgentCancellation::default(),
                session_title_job: None,
                semantic_progress_timeout: None,
                invocation_mode: crate::output::InvocationMode::Print,
                agent_id: None,
                herdr_reporter: None,
            },
        )
        .unwrap();

    assert_eq!(
        std::fs::read_to_string(temp.path().join("dispatch_saw_before_event")).unwrap(),
        "started"
    );
    assert!(after_observed.exists());
    let hook_events = sink.sender_events.lock().unwrap();
    assert_eq!(hook_events.len(), 4);
    assert!(matches!(
        &hook_events[0],
        ActivityEvent::Started { metadata, .. }
            if metadata.fields.iter().any(|(key, value)| key == "phase" && value == "before_tool")
    ));
    assert!(matches!(
        &hook_events[2],
        ActivityEvent::Started { metadata, .. }
            if metadata.fields.iter().any(|(key, value)| key == "phase" && value == "after_tool")
    ));
}

#[cfg(unix)]
#[test]
fn visible_successful_hooks_do_not_persist_hook_diagnostics() {
    let temp = tempfile::TempDir::new().unwrap();
    std::fs::write(temp.path().join("file.txt"), "hello").unwrap();
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    let provider = ScriptedProvider::new(vec![
        vec![read_call("call_1"), ProviderEvent::Done],
        vec![ProviderEvent::Done],
    ]);
    let tools = ToolRuntime::new(temp.path()).unwrap();
    let hooks = HookRuntime::new(
        temp.path(),
        crate::config::HookSettings {
            enabled: true,
            show_in_tui: true,
            before_tool: vec![crate::config::HookDefinition {
                label: Some("successful".into()),
                command: "true".into(),
                ..crate::config::HookDefinition::default()
            }],
            ..crate::config::HookSettings::default()
        },
        true,
    )
    .unwrap();
    let mut sink = ProbeActivitySink::new(|_| {});
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());

    agent
        .run_print_with_tools_streaming_output_inner(
            &provider,
            AgentRunRequest {
                prompt: "read file",
                tools: Some(&tools),
                hooks: Some(&hooks),
                session: Some(&session),
                cwd: temp.path(),
                output_sink: Some(&mut sink),
                cancellation: AgentCancellation::default(),
                session_title_job: None,
                semantic_progress_timeout: None,
                invocation_mode: crate::output::InvocationMode::Print,
                agent_id: None,
                herdr_reporter: None,
            },
        )
        .unwrap();

    assert!(sink.sender_events.lock().unwrap().iter().any(|event| {
        matches!(
            event,
            ActivityEvent::Finished {
                status: ActivityStatus::Success,
                ..
            }
        )
    }));
    assert!(
        !sink
            .outputs
            .iter()
            .any(|event| matches!(event, OutputEvent::HookDiagnostic { .. }))
    );
    let event_types = session
        .read_events()
        .unwrap()
        .iter()
        .map(|event| event.event_type.clone())
        .collect::<Vec<_>>();
    assert_eq!(
        event_types,
        vec![
            "user_input",
            "tool_call",
            "hook_lifecycle",
            "hook_lifecycle",
            "tool_result",
            "assistant_output",
        ]
    );
    assert!(
        !event_types
            .iter()
            .any(|event_type| event_type == "hook_diagnostic")
    );
    assert_eq!(provider.requests()[1].tool_results()[0].output, "hello");
}

#[cfg(unix)]
#[test]
fn before_hook_fail_emits_local_diagnostic_and_skips_tool_dispatch() {
    let temp = tempfile::TempDir::new().unwrap();
    let target = temp.path().join("blocked.txt");
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    let provider = ScriptedProvider::new(vec![
        vec![
            write_call("call_write", "blocked.txt", "should-not-write"),
            ProviderEvent::Done,
        ],
        vec![ProviderEvent::Done],
    ]);
    let tools = ToolRuntime::new(temp.path()).unwrap();
    let hooks = HookRuntime::new(
        temp.path(),
        crate::config::HookSettings {
            enabled: true,
            before_tool: vec![crate::config::HookDefinition {
                label: Some("strict".into()),
                command: "printf before-secret; exit 9".into(),
                failure_policy: Some(crate::config::HookFailurePolicy::Fail),
                ..crate::config::HookDefinition::default()
            }],
            ..crate::config::HookSettings::default()
        },
        true,
    )
    .unwrap();
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
    let mut sink = CapturingOutputSink::default();

    let error = agent
        .run_print_with_tools_streaming_output_inner(
            &provider,
            AgentRunRequest {
                prompt: "write file",
                tools: Some(&tools),
                hooks: Some(&hooks),
                session: Some(&session),
                cwd: temp.path(),
                output_sink: Some(&mut sink),
                cancellation: AgentCancellation::default(),
                session_title_job: None,
                semantic_progress_timeout: None,
                invocation_mode: crate::output::InvocationMode::Print,
                agent_id: None,
                herdr_reporter: None,
            },
        )
        .unwrap_err()
        .to_string();

    assert!(error.contains("before_tool"));
    assert!(!error.contains("before-secret"));
    assert!(!target.exists());
    assert_eq!(provider.requests().len(), 1);
    assert_eq!(
        sink.outputs
            .iter()
            .filter(|event| matches!(event, OutputEvent::HookDiagnostic { .. }))
            .count(),
        1
    );
    assert!(
        !sink
            .outputs
            .iter()
            .any(|event| matches!(event, OutputEvent::ToolResult { .. }))
    );
    assert!(sink.activities.iter().any(|event| matches!(
        event,
        ActivityEvent::Finished {
            status: ActivityStatus::Failed,
            ..
        }
    )));
    let events = session.read_events().unwrap();
    assert_eq!(
        events
            .iter()
            .map(|event| event.event_type.as_str())
            .collect::<Vec<_>>(),
        vec![
            "user_input",
            "tool_call",
            "hook_lifecycle",
            "hook_lifecycle",
            "hook_diagnostic",
        ]
    );
    let hook_event = events
        .iter()
        .find(|event| event.event_type == "hook_diagnostic")
        .unwrap();
    assert_eq!(hook_event.payload["phase"], "before_tool");
    assert_eq!(hook_event.payload["policy"], "fail");
    assert_eq!(hook_event.payload["target_ran"], false);
    assert!(
        !hook_event.payload["message"]
            .as_str()
            .unwrap()
            .contains("before-secret")
    );
    let request_debug = format!("{:?}", provider.requests());
    let cache_material = conversation_cache_material(
        "provider",
        "model",
        agent.system_prompt(),
        provider.requests()[0].conversation_items(),
    );
    for forbidden in [
        "before-secret",
        "hook_diagnostic",
        "before_tool",
        "hook exited with status",
    ] {
        assert!(
            !request_debug.contains(forbidden),
            "request leaked {forbidden}"
        );
        assert!(
            !cache_material.contains(forbidden),
            "material leaked {forbidden}"
        );
    }
}

#[cfg(unix)]
#[test]
fn after_hook_fail_preserves_tool_result_and_stops_before_provider_continuation() {
    let temp = tempfile::TempDir::new().unwrap();
    std::fs::write(temp.path().join("file.txt"), "hello").unwrap();
    let provider = ScriptedProvider::new(vec![
        vec![read_call("call_1"), ProviderEvent::Done],
        vec![
            ProviderEvent::TextDelta("should-not-continue".into()),
            ProviderEvent::Done,
        ],
    ]);
    let tools = ToolRuntime::new(temp.path()).unwrap();
    let hooks = HookRuntime::new(
        temp.path(),
        crate::config::HookSettings {
            enabled: true,
            after_tool: vec![crate::config::HookDefinition {
                label: Some("strict".into()),
                command: "printf after-secret; exit 4".into(),
                failure_policy: Some(crate::config::HookFailurePolicy::Fail),
                ..crate::config::HookDefinition::default()
            }],
            ..crate::config::HookSettings::default()
        },
        true,
    )
    .unwrap();
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());

    let error = agent
        .run_print_with_tools_streaming_output_inner(
            &provider,
            AgentRunRequest {
                prompt: "read file",
                tools: Some(&tools),
                hooks: Some(&hooks),
                session: None,
                cwd: temp.path(),
                output_sink: None,
                cancellation: AgentCancellation::default(),
                session_title_job: None,
                semantic_progress_timeout: None,
                invocation_mode: crate::output::InvocationMode::Print,
                agent_id: None,
                herdr_reporter: None,
            },
        )
        .unwrap_err()
        .to_string();

    assert!(error.contains("after_tool"));
    assert!(!error.contains("after-secret"));
    assert_eq!(provider.requests().len(), 1);
}

#[cfg(unix)]
#[test]
fn after_hook_block_action_stops_before_provider_continuation() {
    let temp = tempfile::TempDir::new().unwrap();
    std::fs::write(temp.path().join("file.txt"), "hello").unwrap();
    let provider = ScriptedProvider::new(vec![
        vec![read_call("call_1"), ProviderEvent::Done],
        vec![
            ProviderEvent::TextDelta("should-not-continue".into()),
            ProviderEvent::Done,
        ],
    ]);
    let tools = ToolRuntime::new(temp.path()).unwrap();
    let hooks = HookRuntime::new(
        temp.path(),
        crate::config::HookSettings {
            enabled: true,
            after_tool: vec![crate::config::HookDefinition {
                label: Some("invalid-after-block".into()),
                command: "exit 4".into(),
                failure_policy: Some(crate::config::HookFailurePolicy::Block),
                ..crate::config::HookDefinition::default()
            }],
            ..crate::config::HookSettings::default()
        },
        true,
    )
    .unwrap();
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());

    let error = agent
        .run_print_with_tools_streaming_output_inner(
            &provider,
            AgentRunRequest {
                prompt: "read file",
                tools: Some(&tools),
                hooks: Some(&hooks),
                session: None,
                cwd: temp.path(),
                output_sink: None,
                cancellation: AgentCancellation::default(),
                session_title_job: None,
                semantic_progress_timeout: None,
                invocation_mode: crate::output::InvocationMode::Print,
                agent_id: None,
                herdr_reporter: None,
            },
        )
        .unwrap_err()
        .to_string();

    assert!(error.contains("after_tool"));
    assert_eq!(provider.requests().len(), 1);
}

#[test]
fn thinking_level_is_attached_to_initial_and_continuation_requests() {
    let temp = tempfile::TempDir::new().unwrap();
    std::fs::write(temp.path().join("file.txt"), "hello").unwrap();
    let provider = ScriptedProvider::new(vec![
        vec![read_call("call_1"), ProviderEvent::Done],
        vec![ProviderEvent::Done],
    ]);
    let tools = ToolRuntime::new(temp.path()).unwrap();
    let agent = AgentSession::new("gpt-5", &[], &SkillDiscovery::default())
        .with_thinking_level(crate::thinking::ThinkingLevel::High);

    agent
        .run_print_with_tools(&provider, "read file", Some(&tools), None, temp.path())
        .unwrap();

    let requests = provider.requests();
    assert_eq!(requests.len(), 2);
    assert!(
        requests
            .iter()
            .all(|request| request.thinking_level == crate::thinking::ThinkingLevel::High)
    );
}

#[test]
fn reasoning_summary_event_reaches_sink_and_session_without_answer_pollution() {
    let temp = tempfile::TempDir::new().unwrap();
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    let provider = ScriptedProvider::new(vec![vec![
        ProviderEvent::ReasoningSummaryDelta("provider ".to_string()),
        ProviderEvent::ReasoningSummaryComplete("provider summary".to_string()),
        ProviderEvent::ResponseItem(json!({
            "id":"rs_1",
            "type":"reasoning",
            "summary":[{"type":"summary_text","text":"provider summary"}],
            "encrypted_content":"opaque"
        })),
        ProviderEvent::TextDelta("answer".to_string()),
        ProviderEvent::Done,
    ]]);
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
    let mut sink = CapturingOutputSink::default();

    let output = agent
        .run_print_with_tools_streaming_output(
            &provider,
            "say hi",
            None,
            Some(&session),
            temp.path(),
            Some(&mut sink),
        )
        .unwrap();

    assert_eq!(output.text, "answer");
    assert!(sink.outputs.iter().any(|event| matches!(
        event,
        OutputEvent::ThinkingSummaryComplete { text } if text == "provider summary"
    )));
    let events = session.read_events().unwrap();
    let reasoning_events = events
        .iter()
        .filter(|event| event.event_type == "reasoning_summary")
        .collect::<Vec<_>>();
    assert_eq!(reasoning_events.len(), 1);
    assert_eq!(reasoning_events[0].payload["text"], "provider summary");
    assert!(events.iter().any(|event| {
        event.event_type == "provider_response_item"
            && event.payload["item"]["encrypted_content"] == "opaque"
    }));
    let assistant_output = events
        .iter()
        .find(|event| event.event_type == "assistant_output")
        .unwrap();
    assert_eq!(assistant_output.payload["text"], "answer");
}

#[test]
fn provider_reasoning_tokens_reach_output_usage_event() {
    let provider = ScriptedProvider::new(vec![vec![
        ProviderEvent::Usage(Usage {
            input: 42,
            output: 1,
            cache_read: 0,
            cache_write: 0,
            total: 43,
            reasoning_tokens: Some(9),
        }),
        ProviderEvent::Done,
    ]]);
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default()).with_context_budget(
        ContextBudget {
            enabled: true,
            max_tokens: 1200,
            reserve_tokens: 0,
            keep_recent_tokens: 0,
        },
    );
    let mut sink = CapturingOutputSink::default();

    let output = agent
        .run_print_with_tools_streaming_output(
            &provider,
            "say hi",
            None,
            None,
            Path::new("."),
            Some(&mut sink),
        )
        .unwrap();

    assert_eq!(output.usage.unwrap().reasoning_tokens, Some(9));
    assert!(sink.outputs.iter().any(|event| matches!(
        event,
        OutputEvent::ContextUsage {
            current_tokens: 42,
            max_tokens: 1200,
            reasoning_tokens: Some(9),
            ..
        }
    )));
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
            reasoning_tokens: None,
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
    assert_eq!(output.total_tokens, Some(10));
}

#[test]
fn streaming_aggregates_exact_usage_total_tokens_only() {
    let provider = ScriptedProvider::new(vec![vec![
        ProviderEvent::UsagePartial(Usage {
            input: 99,
            output: 1,
            cache_read: 0,
            cache_write: 0,
            total: 100,
            reasoning_tokens: None,
        }),
        ProviderEvent::Usage(Usage {
            input: 4,
            output: 6,
            cache_read: 0,
            cache_write: 0,
            total: 0,
            reasoning_tokens: None,
        }),
        ProviderEvent::Usage(Usage {
            input: 1,
            output: 2,
            cache_read: 0,
            cache_write: 0,
            total: 50,
            reasoning_tokens: None,
        }),
        ProviderEvent::Done,
    ]]);
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());

    let output = agent
        .run_print_with_tools_streaming(&provider, "count", None, None, Path::new("."), None)
        .unwrap();

    assert_eq!(output.total_tokens, Some(60));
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
fn agent_skips_whitespace_only_assistant_persistence() {
    let temp = tempfile::TempDir::new().unwrap();
    let provider = ScriptedProvider::new(vec![vec![
        ProviderEvent::TextDelta("\n\n".to_string()),
        ProviderEvent::Done,
    ]]);
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
    let mut sink = CapturingOutputSink::default();

    let output = agent
        .run_print_with_tools_streaming_output(
            &provider,
            "blank",
            None,
            Some(&session),
            temp.path(),
            Some(&mut sink),
        )
        .unwrap();

    assert_eq!(output.text, "");
    assert!(
        sink.outputs
            .iter()
            .any(|event| matches!(event, OutputEvent::AssistantDelta { text } if text == "\n\n"))
    );
    assert!(
        sink.outputs.iter().any(
            |event| matches!(event, OutputEvent::AssistantComplete { text } if text == "\n\n")
        )
    );
    let events = session.read_events().unwrap();
    assert_eq!(
        events
            .iter()
            .map(|event| event.event_type.as_str())
            .collect::<Vec<_>>(),
        vec!["user_input"]
    );
}

#[test]
fn agent_preserves_assistant_text_when_batch_contains_visible_content() {
    let temp = tempfile::TempDir::new().unwrap();
    let provider = ScriptedProvider::new(vec![vec![
        ProviderEvent::TextDelta("\n\n".to_string()),
        ProviderEvent::TextDelta("visible".to_string()),
        ProviderEvent::Done,
    ]]);
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());

    let output = agent
        .run_print_with_tools_streaming_output(
            &provider,
            "blank prefix",
            None,
            Some(&session),
            temp.path(),
            None,
        )
        .unwrap();

    assert_eq!(output.text, "\n\nvisible");
    let events = session.read_events().unwrap();
    assert_eq!(assistant_chunk_text(&events), "\n\nvisible");
    let assistant_output = events
        .iter()
        .find(|event| event.event_type == "assistant_output")
        .unwrap();
    assert_eq!(assistant_output.payload["text"], "\n\nvisible");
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
    assert!(
        !events
            .iter()
            .any(|event| event.event_type == "assistant_output")
    );
}

#[test]
fn provider_error_does_not_emit_assistant_complete_for_partial_output() {
    let temp = tempfile::TempDir::new().unwrap();
    let provider = FailingProvider {
        events: vec![ProviderEvent::TextDelta("partial".to_string())],
    };
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
    let mut sink = CapturingOutputSink::default();

    let error = agent
        .run_print_with_tools_streaming_output(
            &provider,
            "say",
            None,
            Some(&session),
            temp.path(),
            Some(&mut sink),
        )
        .unwrap_err()
        .to_string();

    assert_eq!(error, "provider broke");
    assert!(
        sink.outputs.iter().any(
            |event| matches!(event, OutputEvent::AssistantDelta { text } if text == "partial")
        )
    );
    assert!(
        !sink
            .outputs
            .iter()
            .any(|event| matches!(event, OutputEvent::AssistantComplete { .. }))
    );
    let events = session.read_events().unwrap();
    assert_eq!(assistant_chunk_text(&events), "partial");
    assert!(
        !events
            .iter()
            .any(|event| event.event_type == "assistant_output")
    );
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
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default()).with_context_budget(
        crate::context::ContextBudget {
            max_tokens: 1_200,
            reserve_tokens: 0,
            ..crate::context::ContextBudget::default()
        },
    );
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
            max_tokens: 1_200,
            ..
        } if current_tokens > 0
    ));
    assert!(matches!(
        sink.outputs[2],
        OutputEvent::AssistantDelta { .. }
    ));
}

#[test]
fn streaming_context_usage_projection_updates_during_assistant_delta() {
    let long_delta = "tokenized streaming output ".repeat(80);
    let provider = ScriptedProvider::new(vec![vec![
        ProviderEvent::TextDelta(long_delta.clone()),
        ProviderEvent::Done,
    ]]);
    let agent = AgentSession::new("gpt-5.5", &[], &SkillDiscovery::default()).with_context_budget(
        crate::context::ContextBudget {
            max_tokens: 1_200,
            reserve_tokens: 0,
            ..crate::context::ContextBudget::default()
        },
    );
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

    let delta_position = sink
        .outputs
        .iter()
        .position(
            |event| matches!(event, OutputEvent::AssistantDelta { text } if text == &long_delta),
        )
        .unwrap();
    let projection_position = sink
        .outputs
        .iter()
        .position(|event| {
            matches!(
                event,
                OutputEvent::ContextUsage {
                    source: crate::output::ContextUsageSource::TokenizerProjection,
                    request_sequence: 0,
                    ..
                }
            )
        })
        .expect("streaming projection event");
    assert!(delta_position < projection_position);
}

#[test]
fn streaming_context_usage_projection_counts_pending_delta_batch() {
    let provider = ScriptedProvider::new(vec![
        (0..6)
            .map(|_| ProviderEvent::TextDelta("x".repeat(100)))
            .chain(std::iter::once(ProviderEvent::Done))
            .collect(),
    ]);
    let agent =
        AgentSession::new("model", &[], &SkillDiscovery::default()).with_provider_id("local-ai");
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

    let projected_tokens = sink
        .outputs
        .iter()
        .filter_map(|event| match event {
            OutputEvent::ContextUsage {
                current_tokens,
                source: crate::output::ContextUsageSource::FallbackProjection,
                ..
            } => Some(*current_tokens),
            _ => None,
        })
        .max()
        .expect("fallback projection event");

    assert!(
        projected_tokens >= 150,
        "projected_tokens={projected_tokens}"
    );
}

#[test]
fn streaming_context_usage_projection_is_coalesced_for_small_deltas() {
    let provider = ScriptedProvider::new(vec![
        (0..10)
            .map(|_| ProviderEvent::TextDelta("a".to_string()))
            .chain(std::iter::once(ProviderEvent::Done))
            .collect(),
    ]);
    let agent = AgentSession::new("gpt-5.5", &[], &SkillDiscovery::default());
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

    let projections = sink
        .outputs
        .iter()
        .filter(|event| {
            matches!(
                event,
                OutputEvent::ContextUsage {
                    source: crate::output::ContextUsageSource::TokenizerProjection,
                    ..
                }
            )
        })
        .count();
    assert_eq!(projections, 1);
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
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default()).with_context_budget(
        crate::context::ContextBudget {
            max_tokens: 1_200,
            reserve_tokens: 0,
            ..crate::context::ContextBudget::default()
        },
    );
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
            OutputEvent::ContextUsage {
                max_tokens,
                source:
                    crate::output::ContextUsageSource::FallbackEstimate
                    | crate::output::ContextUsageSource::TokenizerEstimate,
                ..
            } => {
                assert_eq!(*max_tokens, 1_200);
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
        .position(|event| matches!(event, OutputEvent::AssistantDelta { text } if text == "done"))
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
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default()).with_context_budget(
        crate::context::ContextBudget {
            max_tokens: 1200,
            reserve_tokens: 0,
            ..crate::context::ContextBudget::default()
        },
    );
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
            max_tokens: 1200,
            ..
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
            OutputEvent::ContextUsage { .. },
            OutputEvent::ToolStarted { .. },
            OutputEvent::ToolResult { .. },
            OutputEvent::AssistantComplete { text: first_complete },
            OutputEvent::ContextUsage { .. },
            OutputEvent::AssistantDelta { text: second },
            OutputEvent::ContextUsage { .. },
            OutputEvent::AssistantComplete { text: complete },
        ] if first == "I'll read."
            && first_complete == "I'll read."
            && second == "Done."
            && complete == "Done."
    ));
    assert!(matches!(
        provider.requests()[1].conversation_items()[2],
        ProviderConversationItem::Message(ref message)
            if message.role == crate::providers::MessageRole::Assistant
                && message.content == "I'll read."
    ));
    assert!(matches!(
        provider.requests()[1].conversation_items()[3],
        ProviderConversationItem::ResponseItem(ref item)
            if item["type"] == "function_call" && item["call_id"] == "call_1"
    ));
    assert!(matches!(
        provider.requests()[1].conversation_items()[4],
        ProviderConversationItem::ToolResult(ref result)
            if result.call_id == "call_1" && result.output == "file contents"
    ));
}

#[test]
fn assistant_complete_emitted_after_tool_result_for_pre_tool_segment_recovery() {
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
            OutputEvent::ContextUsage { .. },
            OutputEvent::ToolStarted { .. },
            OutputEvent::ToolResult { .. },
            OutputEvent::AssistantComplete { text: first_complete },
            OutputEvent::ContextUsage { .. },
            OutputEvent::AssistantDelta { text: second_delta },
            OutputEvent::ContextUsage { .. },
            OutputEvent::AssistantComplete { text: second_complete },
        ] if first_delta == "I'll read."
            && first_complete == "I'll read."
            && second_delta == "Done."
            && second_complete == "Done."
    ));
}

#[test]
fn write_tool_start_event_precedes_result_and_provider_gets_raw_output() {
    let temp = tempfile::TempDir::new().unwrap();
    let target = temp.path().join("new.txt");
    let provider = ScriptedProvider::new(vec![
        vec![
            write_call("call_write", "new.txt", "secret payload"),
            ProviderEvent::Done,
        ],
        vec![ProviderEvent::Done],
    ]);
    let tools = ToolRuntime::new(temp.path()).unwrap();
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
    let mut sink = CapturingOutputSink::default();

    agent
        .run_print_with_tools_streaming_output(
            &provider,
            "write file",
            Some(&tools),
            None,
            temp.path(),
            Some(&mut sink),
        )
        .unwrap();

    let start_position = sink
        .outputs
        .iter()
        .position(|event| matches!(event, OutputEvent::ToolStarted { call, .. } if call.id == "call_write"))
        .unwrap();
    let result_position = sink
        .outputs
        .iter()
        .position(|event| matches!(event, OutputEvent::ToolResult { call, .. } if call.id == "call_write"))
        .unwrap();
    assert!(start_position < result_position);
    assert_eq!(std::fs::read_to_string(target).unwrap(), "secret payload");
    let requests = provider.requests();
    assert!(requests[1].tool_results()[0].output.contains("wrote"));
    assert!(!requests[1].tool_results()[0].output.contains("RUNNING"));
    assert!(!requests[1].tool_results()[0].output.contains("TOOL START"));
}

#[test]
fn edit_tool_start_event_precedes_failure_result_and_provider_gets_raw_error() {
    let temp = tempfile::TempDir::new().unwrap();
    std::fs::write(temp.path().join("file.txt"), "hello").unwrap();
    let provider = ScriptedProvider::new(vec![
        vec![
            edit_call("call_edit", "file.txt", "missing", "secret replacement"),
            ProviderEvent::Done,
        ],
        vec![ProviderEvent::Done],
    ]);
    let tools = ToolRuntime::new(temp.path()).unwrap();
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
    let mut sink = CapturingOutputSink::default();

    agent
        .run_print_with_tools_streaming_output(
            &provider,
            "edit file",
            Some(&tools),
            None,
            temp.path(),
            Some(&mut sink),
        )
        .unwrap();

    let start_position = sink
        .outputs
        .iter()
        .position(|event| matches!(event, OutputEvent::ToolStarted { call, .. } if call.id == "call_edit"))
        .unwrap();
    let result_position = sink
        .outputs
        .iter()
        .position(|event| matches!(event, OutputEvent::ToolResult { call, result, .. } if call.id == "call_edit" && !result.success))
        .unwrap();
    assert!(start_position < result_position);
    let requests = provider.requests();
    assert_eq!(
        requests[1].tool_results()[0].output,
        sink.outputs
            .iter()
            .find_map(|event| match event {
                OutputEvent::ToolResult { result, .. } => Some(result.content.clone()),
                _ => None,
            })
            .unwrap()
    );
    assert!(!requests[1].tool_results()[0].output.contains("RUNNING"));
    assert!(!requests[1].tool_results()[0].output.contains("TOOL START"));
}

#[test]
fn write_start_activity_happens_before_file_mutation_and_session_order_is_unchanged() {
    struct FileAbsentOnStartSink {
        target: std::path::PathBuf,
        outputs: Vec<OutputEvent>,
        activities: Vec<ActivityEvent>,
    }

    impl AgentOutputSink for FileAbsentOnStartSink {
        fn assistant_delta(&mut self, _text: &str) -> anyhow::Result<()> {
            Ok(())
        }

        fn output_event(&mut self, event: OutputEvent) -> anyhow::Result<()> {
            self.outputs.push(event);
            Ok(())
        }

        fn activity_event(&mut self, event: ActivityEvent) -> anyhow::Result<()> {
            if matches!(event, ActivityEvent::Started { .. }) {
                assert!(
                    !self.target.exists(),
                    "write executed before started activity event"
                );
            }
            self.activities.push(event);
            Ok(())
        }

        fn tool_block(&mut self, _block: &str) -> anyhow::Result<()> {
            Ok(())
        }
    }

    let temp = tempfile::TempDir::new().unwrap();
    let target = temp.path().join("new.txt");
    let provider = ScriptedProvider::new(vec![
        vec![
            write_call("call_write", "new.txt", "hello"),
            ProviderEvent::Done,
        ],
        vec![ProviderEvent::Done],
    ]);
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    let tools = ToolRuntime::new(temp.path()).unwrap();
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
    let mut sink = FileAbsentOnStartSink {
        target,
        outputs: Vec::new(),
        activities: Vec::new(),
    };

    agent
        .run_print_with_tools_streaming_output(
            &provider,
            "write file",
            Some(&tools),
            Some(&session),
            temp.path(),
            Some(&mut sink),
        )
        .unwrap();

    assert!(matches!(
        sink.activities.as_slice(),
        [
            ActivityEvent::Started { .. },
            ActivityEvent::Finished { .. }
        ]
    ));
    let event_types = session
        .read_events()
        .unwrap()
        .into_iter()
        .map(|event| event.event_type)
        .collect::<Vec<_>>();
    assert_eq!(
        event_types,
        vec!["user_input", "tool_call", "tool_result", "assistant_output"]
    );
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
    assert_eq!(requests[1].tool_results()[0].output, "hello");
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

    assert!(
        sink.activities
            .iter()
            .all(|event| !matches!(event, ActivityEvent::Delta { .. }))
    );
    assert!(
        sink.outputs
            .iter()
            .any(|event| matches!(event, OutputEvent::ToolResult { .. }))
    );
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
    assert_eq!(requests[1].tool_results()[0].call_id, "");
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
    assert!(requests[0].tool_results().is_empty());
    assert_eq!(requests[1].response_items()[0]["type"], "function_call");
    assert_eq!(requests[1].response_items()[0]["call_id"], "call_1");
    assert_eq!(
        requests[1].response_items()[1]["type"],
        "function_call_output"
    );
    assert_eq!(requests[1].response_items()[1]["output"], "hello");
    assert_eq!(requests[1].tool_results()[0].call_id, "call_1");
    assert_eq!(requests[1].tool_results()[0].output, "hello");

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
    assert!(!sink.blocks[0].contains("TOOL START"));
    assert!(sink.blocks[0].contains("OUTPUT:\nhello"));
    assert_eq!(output.tool_results[0].content, "hello");
    assert!(!output.tool_results[0].content.contains("TOOL START"));
    let requests = provider.requests();
    assert_eq!(requests[1].tool_results()[0].output, "hello");
    assert_eq!(requests[1].response_items()[1]["output"], "hello");
    assert!(!requests[1].tool_results()[0].output.contains("TOOL START"));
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
        requests[1].tool_results()[0].output,
        output.tool_results[0].content
    );
    assert!(!requests[1].tool_results()[0].output.contains("TOOL START"));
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
                display: crate::tools::ToolResultDisplay::default(),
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
    assert_eq!(requests[1].tool_results()[0].call_id, "call_subagents");
    assert_eq!(
        requests[1].tool_results()[0].tool_name,
        "parallel_subagents"
    );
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
fn tool_calls_with_different_ids_are_not_duplicates() {
    let temp = tempfile::TempDir::new().unwrap();
    std::fs::write(temp.path().join("file.txt"), "hello").unwrap();
    let provider = ScriptedProvider::new(vec![
        vec![
            ProviderEvent::ToolCall(ToolCall {
                id: "call_1".to_string(),
                name: "read".to_string(),
                arguments: json!({"path":"file.txt","offset":0}),
            }),
            ProviderEvent::Done,
        ],
        vec![
            ProviderEvent::ToolCall(ToolCall {
                id: "call_2".to_string(),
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

    assert_eq!(output.tool_results.len(), 2);
    assert_eq!(provider.requests().len(), 3);
}

#[test]
fn conflicting_duplicate_tool_call_id_stops_before_second_dispatch() {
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
    ]);
    let tools = ToolRuntime::new(temp.path()).unwrap();
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());

    let error = agent
        .run_print_with_tools(&provider, "read offsets", Some(&tools), None, temp.path())
        .unwrap_err()
        .to_string();

    assert!(error.contains("conflicting duplicate tool call id"));
    assert_eq!(provider.requests().len(), 2);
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
fn agent_continues_past_former_provider_tool_budget() {
    let temp = tempfile::TempDir::new().unwrap();
    std::fs::write(temp.path().join("file.txt"), "hello").unwrap();
    let mut responses = (0..40)
        .map(|index| vec![read_call(&format!("call_{index}")), ProviderEvent::Done])
        .collect::<Vec<_>>();
    responses.push(vec![
        ProviderEvent::TextDelta("done".to_string()),
        ProviderEvent::Done,
    ]);
    let provider = ScriptedProvider::new(responses);
    let tools = ToolRuntime::new(temp.path()).unwrap();
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());

    let output = agent
        .run_print_with_tools(&provider, "loop", Some(&tools), None, temp.path())
        .unwrap();

    assert_eq!(output.text, "done");
    assert_eq!(output.tool_results.len(), 40);
    assert!(output.tool_results.iter().all(|result| result.success));
    let requests = provider.requests();
    assert_eq!(requests.len(), 41);
    let continuation_call_ids = requests
        .iter()
        .skip(1)
        .map(|request| request.tool_results().last().unwrap().call_id.clone())
        .collect::<Vec<_>>();
    let expected_call_ids = (0..40)
        .map(|index| format!("call_{index}"))
        .collect::<Vec<_>>();
    assert_eq!(continuation_call_ids, expected_call_ids);
    assert_eq!(
        requests[32].tool_results().last().unwrap().call_id,
        "call_31"
    );
    assert_eq!(
        requests[33].tool_results().last().unwrap().call_id,
        "call_32"
    );
    assert!(requests[33].response_items().len() >= requests[32].response_items().len());
    assert!(requests[33].response_items().iter().any(|item| {
        item.get("type").and_then(serde_json::Value::as_str) == Some("function_call")
            && item.get("call_id").and_then(serde_json::Value::as_str) == Some("call_32")
    }));
    assert!(requests[33].response_items().iter().any(|item| {
        item.get("type").and_then(serde_json::Value::as_str) == Some("function_call_output")
            && item.get("call_id").and_then(serde_json::Value::as_str) == Some("call_32")
    }));
}

#[test]
fn required_user_input_append_failure_blocks_provider_run() {
    let temp = tempfile::TempDir::new().unwrap();
    let sessions_root = temp.path().join("sessions");
    let manager = crate::sessions::SessionManager::new(sessions_root.clone());
    let session = manager.create().unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&sessions_root, std::fs::Permissions::from_mode(0o500)).unwrap();
    }
    #[cfg(not(unix))]
    std::fs::create_dir_all(session.path()).unwrap();
    let provider = ScriptedProvider::new(vec![vec![ProviderEvent::Done]]);
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());

    let error = agent
        .run_print_with_tools(&provider, "persist me", None, Some(&session), temp.path())
        .unwrap_err()
        .to_string();

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&sessions_root, std::fs::Permissions::from_mode(0o700)).unwrap();
    }
    assert!(error.contains("failed to persist user input before provider run"));
    assert_eq!(provider.requests().len(), 0);
}

#[test]
fn resumed_session_replays_prior_history_before_current_prompt() {
    let temp = tempfile::TempDir::new().unwrap();
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    for (event_type, payload) in [
        ("user_input", json!({"text":"prior request"})),
        ("assistant_output", json!({"text":"prior answer"})),
    ] {
        session
            .append(&SessionEvent::new(
                event_type,
                session.id().to_string(),
                temp.path().to_path_buf(),
                payload,
            ))
            .unwrap();
    }
    let provider = ScriptedProvider::new(vec![vec![ProviderEvent::Done]]);
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());

    agent
        .run_print_with_tools(
            &provider,
            "current request",
            None,
            Some(&session),
            temp.path(),
        )
        .unwrap();

    let items = provider.requests()[0].conversation_items().to_vec();
    assert!(matches!(
        &items[0],
        ProviderConversationItem::Message(message)
            if message.role == crate::providers::MessageRole::System
    ));
    assert!(matches!(
        &items[1],
        ProviderConversationItem::Message(message)
            if message.role == crate::providers::MessageRole::User && message.content == "prior request"
    ));
    assert!(matches!(
        &items[2],
        ProviderConversationItem::Message(message)
            if message.role == crate::providers::MessageRole::Assistant && message.content == "prior answer"
    ));
    assert!(matches!(
        items.last().unwrap(),
        ProviderConversationItem::Message(message)
            if message.role == crate::providers::MessageRole::User && message.content == "current request"
    ));
}

#[test]
fn old_plan_before_recent_slice_remains_provider_visible() {
    let temp = tempfile::TempDir::new().unwrap();
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    let marker = "ANCIENT_PLAN_MARKER";
    session
        .append(&SessionEvent::new(
            "user_input",
            session.id().to_string(),
            temp.path().to_path_buf(),
            json!({"text": marker}),
        ))
        .unwrap();
    for index in 0..80 {
        session
            .append(&SessionEvent::new(
                "user_input",
                session.id().to_string(),
                temp.path().to_path_buf(),
                json!({"text": format!("recent filler {index} {}", "x".repeat(1200))}),
            ))
            .unwrap();
    }
    let provider = ScriptedProvider::new(vec![vec![ProviderEvent::Done]]);
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default()).with_context_budget(
        crate::context::ContextBudget {
            enabled: false,
            keep_recent_tokens: 1,
            ..crate::context::ContextBudget::default()
        },
    );

    agent
        .run_print_with_tools(&provider, "current", None, Some(&session), temp.path())
        .unwrap();

    assert!(
        provider.requests()[0]
            .conversation_items()
            .iter()
            .any(|item| matches!(
                item,
                ProviderConversationItem::Message(message) if message.content == marker
            ))
    );
}

#[test]
fn provider_response_items_are_persisted_for_replay() {
    let temp = tempfile::TempDir::new().unwrap();
    std::fs::write(temp.path().join("file.txt"), "hello").unwrap();
    let response_item = json!({
        "type": "function_call",
        "call_id": "call_1",
        "name": "read",
        "arguments": "{\"path\":\"file.txt\"}",
        "status": "completed"
    });
    let provider = ScriptedProvider::new(vec![
        vec![
            ProviderEvent::ResponseItem(response_item.clone()),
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

    let events = session.read_events().unwrap();
    assert!(events.iter().any(|event| {
        event.event_type == "provider_response_item" && event.payload["item"] == response_item
    }));
}

#[test]
fn current_turn_replay_preserves_text_response_item_tool_result_order() {
    let temp = tempfile::TempDir::new().unwrap();
    std::fs::write(temp.path().join("file.txt"), "file body").unwrap();
    let response_item = json!({
        "type": "function_call",
        "call_id": "call_1",
        "name": "read",
        "arguments": "{\"path\":\"file.txt\"}",
        "status": "completed"
    });
    let provider = ScriptedProvider::new(vec![
        vec![
            ProviderEvent::TextDelta("I'll read.".to_string()),
            ProviderEvent::ResponseItem(response_item.clone()),
            read_call("call_1"),
            ProviderEvent::Done,
        ],
        vec![ProviderEvent::Done],
    ]);
    let tools = ToolRuntime::new(temp.path()).unwrap();
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());

    agent
        .run_print_with_tools_streaming_output(
            &provider,
            "read file",
            Some(&tools),
            None,
            temp.path(),
            None,
        )
        .unwrap();

    let requests = provider.requests();
    assert_eq!(requests.len(), 2);
    let continuation = requests[1].conversation_items();
    let assistant_index = continuation
        .iter()
        .position(|item| {
            matches!(
                item,
                ProviderConversationItem::Message(message)
                    if message.role == crate::providers::MessageRole::Assistant
                        && message.content == "I'll read."
            )
        })
        .unwrap();
    let response_index = continuation
        .iter()
        .position(|item| item == &ProviderConversationItem::ResponseItem(response_item.clone()))
        .unwrap();
    let tool_result_index = continuation
        .iter()
        .position(|item| {
            matches!(
                item,
                ProviderConversationItem::ToolResult(result)
                    if result.call_id == "call_1" && result.output == "file body"
            )
        })
        .unwrap();

    assert!(assistant_index < response_index);
    assert!(response_index < tool_result_index);
}

#[test]
fn durable_response_item_order_flushes_assistant_chunk_before_provider_item() {
    let temp = tempfile::TempDir::new().unwrap();
    std::fs::write(temp.path().join("file.txt"), "file body").unwrap();
    let response_item = json!({
        "type": "function_call",
        "call_id": "call_1",
        "name": "read",
        "arguments": "{\"path\":\"file.txt\"}",
        "status": "completed"
    });
    let provider = ScriptedProvider::new(vec![
        vec![
            ProviderEvent::TextDelta("I'll read.".to_string()),
            ProviderEvent::ResponseItem(response_item.clone()),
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
        .run_print_with_tools_streaming_output(
            &provider,
            "read file",
            Some(&tools),
            Some(&session),
            temp.path(),
            None,
        )
        .unwrap();

    let events = session.read_events().unwrap();
    let event_types = events
        .iter()
        .map(|event| event.event_type.as_str())
        .collect::<Vec<_>>();
    assert_eq!(
        event_types,
        vec![
            "user_input",
            "assistant_chunk",
            "provider_response_item",
            "tool_call",
            "tool_result",
            "assistant_output",
        ]
    );
    assert_eq!(events[1].payload["text"], "I'll read.");
    assert_eq!(events[2].payload["item"], response_item);

    let replay = build_conversation_replay(Some(&session)).unwrap();
    let assistant_index = replay
        .items
        .iter()
        .position(|item| {
            matches!(
                item,
                ProviderConversationItem::Message(message)
                    if message.role == crate::providers::MessageRole::Assistant
                        && message.content == "I'll read."
            )
        })
        .unwrap();
    let response_index = replay
        .items
        .iter()
        .position(|item| item == &ProviderConversationItem::ResponseItem(response_item.clone()))
        .unwrap();
    let tool_result_index = replay
        .items
        .iter()
        .position(|item| {
            matches!(
                item,
                ProviderConversationItem::ToolResult(result)
                    if result.call_id == "call_1" && result.output == "file body"
            )
        })
        .unwrap();
    assert!(assistant_index < response_index);
    assert!(response_index < tool_result_index);
    assert_eq!(
        replay
            .items
            .iter()
            .filter(|item| matches!(item, ProviderConversationItem::Message(message) if message.role == crate::providers::MessageRole::Assistant && message.content == "I'll read."))
            .count(),
        1
    );

    let requests = provider.requests();
    let continuation = requests[1].conversation_items();
    let assistant_index = continuation
        .iter()
        .position(|item| {
            matches!(
                item,
                ProviderConversationItem::Message(message)
                    if message.role == crate::providers::MessageRole::Assistant
                        && message.content == "I'll read."
            )
        })
        .unwrap();
    let response_index = continuation
        .iter()
        .position(|item| item == &ProviderConversationItem::ResponseItem(response_item.clone()))
        .unwrap();
    let tool_result_index = continuation
        .iter()
        .position(|item| {
            matches!(
                item,
                ProviderConversationItem::ToolResult(result)
                    if result.call_id == "call_1" && result.output == "file body"
            )
        })
        .unwrap();
    assert!(assistant_index < response_index);
    assert!(response_index < tool_result_index);
}

#[test]
fn continuation_over_window_fails_before_provider_dispatch() {
    let temp = tempfile::TempDir::new().unwrap();
    std::fs::write(temp.path().join("file.txt"), "x".repeat(60_000)).unwrap();
    let provider = ScriptedProvider::new(vec![
        vec![read_call("call_1"), ProviderEvent::Done],
        vec![ProviderEvent::Done],
    ]);
    let tools = ToolRuntime::new(temp.path()).unwrap();
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default()).with_context_budget(
        crate::context::ContextBudget {
            max_tokens: 20_000,
            reserve_tokens: 10_000,
            ..crate::context::ContextBudget::default()
        },
    );

    let error = agent
        .run_print_with_tools(&provider, "read", Some(&tools), None, temp.path())
        .unwrap_err()
        .to_string();

    assert!(error.contains("no history was omitted"));
    assert_eq!(provider.requests().len(), 1);
}

#[test]
fn prompt_context_replays_full_structured_session_events() {
    let temp = tempfile::TempDir::new().unwrap();
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    let old_type = format!("{}_{}", "context", "compaction");
    session
        .append(&SessionEvent::new(
            old_type.clone(),
            session.id().to_string(),
            temp.path().to_path_buf(),
            json!({"summary":"old summary line"}),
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
    assert!(matches!(
        &requests[0].conversation_items()[0],
        ProviderConversationItem::Message(message)
            if message.role == crate::providers::MessageRole::System
                && !message.content.contains("Session context for continuity")
    ));
    assert!(requests[0].conversation_items().iter().any(|item| matches!(
        item,
        ProviderConversationItem::Message(message)
            if message.role == crate::providers::MessageRole::User
                && message.content == "recent line"
    )));
    assert!(matches!(
        requests[0].conversation_items().last().unwrap(),
        ProviderConversationItem::Message(message)
            if message.role == crate::providers::MessageRole::User && message.content == "next"
    ));
}

#[test]
fn context_cache_entry_reuses_material_for_key() {
    let temp = tempfile::TempDir::new().unwrap();
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    let response_item = json!({
        "type": "function_call",
        "call_id": "call_1",
        "name": "read",
        "arguments": "{\"path\":\"a.txt\"}",
        "status": "completed"
    });
    for (event_type, payload) in [
        ("user_input", json!({"text":"prior request"})),
        (
            "provider_response_item",
            json!({"item": response_item.clone()}),
        ),
        (
            "tool_call",
            json!({"id":"call_1","name":"read","arguments":{"path":"a.txt"}}),
        ),
        (
            "tool_result",
            json!({"call_id":"call_1","result":{"tool_name":"read","success":true,"content":"file contents"}}),
        ),
        ("assistant_output", json!({"text":"done"})),
    ] {
        session
            .append(&SessionEvent::new(
                event_type,
                session.id().to_string(),
                temp.path().to_path_buf(),
                payload,
            ))
            .unwrap();
    }
    let cache_dir = temp.path().join("cache");
    let provider = ScriptedProvider::new(vec![vec![ProviderEvent::Done]]);
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default())
        .with_provider_id("provider")
        .with_context_cache_dir(cache_dir.clone());
    let conversation = agent
        .build_initial_conversation("next request", Some(&session))
        .unwrap();
    let expected_material = conversation_cache_material(
        &agent.provider_id,
        &agent.model,
        &agent.system_prompt,
        &conversation.conversation,
    );
    let expected_key = ContextCache::key_for_material(&expected_material, &[]);

    agent
        .run_print_with_tools(&provider, "next request", None, Some(&session), temp.path())
        .unwrap();

    let cache_event = session
        .read_events()
        .unwrap()
        .into_iter()
        .find(|event| event.event_type == "context_cache")
        .unwrap();
    assert_eq!(cache_event.payload["status"], "miss_write");
    assert_eq!(cache_event.payload["key"], expected_key);
    let entry = ContextCache::new(cache_dir)
        .read(&expected_key)
        .unwrap()
        .unwrap();
    assert_eq!(entry.key, expected_key);
    assert_eq!(entry.input_material, expected_material);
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
    let conversation = agent
        .build_initial_conversation("same", Some(&session))
        .unwrap();
    let key = ContextCache::key_for_conversation(
        &agent.provider_id,
        &agent.model,
        &agent.system_prompt,
        &conversation.conversation,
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
fn over_window_full_history_fails_before_provider_dispatch() {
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
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default()).with_context_budget(
        crate::context::ContextBudget {
            max_tokens: 220,
            reserve_tokens: 20,
            keep_recent_tokens: 400,
            ..crate::context::ContextBudget::default()
        },
    );

    let error = agent
        .run_print_with_tools(&provider, "next", None, Some(&session), temp.path())
        .unwrap_err()
        .to_string();

    assert!(error.contains("full session history request is estimated"));
    assert!(error.contains("exceeding threshold"));
    assert_eq!(provider.requests().len(), 0);
    let events = session.read_events().unwrap();
    assert!(
        !events
            .iter()
            .any(|event| event.event_type == "context_cache")
    );
    assert!(
        !events
            .iter()
            .any(|event| event.event_type == "user_input" && event.payload["text"] == "next")
    );
}

#[test]
fn extremely_small_context_budget_fails_before_provider() {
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
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default()).with_context_budget(
        crate::context::ContextBudget {
            max_tokens: 1,
            reserve_tokens: 0,
            keep_recent_tokens: 1,
            ..crate::context::ContextBudget::default()
        },
    );

    let error = agent
        .run_print_with_tools(&provider, "next", None, Some(&session), temp.path())
        .unwrap_err()
        .to_string();

    assert!(error.contains("full session history request is estimated"));
    assert!(error.contains("exceeding threshold"));
    assert!(provider.requests().is_empty());
}

#[test]
fn bash_mode_runner_emits_transient_tool_events_without_auth_or_session_persistence() {
    let temp = tempfile::TempDir::new().unwrap();
    let paths = crate::config::McPaths::from_root(temp.path().join("mc"));
    let config = crate::config::EffectiveConfig {
        provider: Some(crate::providers::OPENAI_CODEX_PROVIDER.to_string()),
        model: Some("test-model".to_string()),
        no_color: false,
        file_autocomplete_respects_gitignore: true,
        custom_providers: std::collections::BTreeMap::new(),
        thinking_level: crate::thinking::ThinkingLevel::Default,
        api_key: None,
        auth: None,
        paths,
    };
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    let skills = SkillDiscovery::default();
    let mut sink = CapturingOutputSink::default();

    let output = runner::run_bash_mode_once(
        &config,
        &skills,
        runner::ProviderRunOptions {
            settings: Some(crate::config::Settings::default()),
            prompt: "!printf hi",
            session: Some(&session),
            cwd: temp.path(),
            output_sink: Some(&mut sink),
            selected_primary_agent: None,
            cancellation: None,
            session_title_notifier: None,
            invocation_mode: crate::output::InvocationMode::Shell,
        },
    )
    .unwrap();

    assert_eq!(output.tool_results.len(), 1);
    assert!(
        output.tool_results[0].success,
        "{}",
        output.tool_results[0].content
    );
    assert_eq!(output.tool_results[0].metadata["stdout"], "hi");
    assert!(matches!(sink.outputs[0], OutputEvent::SessionHeader { .. }));
    assert!(
        matches!(sink.outputs[1], OutputEvent::BashCommand { ref command } if command == "printf hi")
    );
    assert!(
        !sink
            .outputs
            .iter()
            .any(|event| matches!(event, OutputEvent::UserPrompt { .. }))
    );
    assert!(sink.outputs.iter().any(
        |event| matches!(event, OutputEvent::ToolStarted { call, .. } if call.name == "bash")
    ));
    assert!(sink.outputs.iter().any(|event| matches!(event, OutputEvent::ToolResult { call, result, .. } if call.name == "bash" && result.metadata["stdout"] == "hi")));
    let events = session.read_events().unwrap();
    assert!(events.is_empty(), "events: {events:?}");
}

#[test]
fn bash_mode_runner_failure_stays_transient_to_session() {
    let temp = tempfile::TempDir::new().unwrap();
    let paths = crate::config::McPaths::from_root(temp.path().join("mc"));
    crate::config::write_settings(&paths, &crate::config::Settings::default()).unwrap();
    let config = crate::config::EffectiveConfig {
        provider: Some(crate::providers::OPENAI_CODEX_PROVIDER.to_string()),
        model: Some("test-model".to_string()),
        no_color: false,
        file_autocomplete_respects_gitignore: true,
        custom_providers: std::collections::BTreeMap::new(),
        thinking_level: crate::thinking::ThinkingLevel::Default,
        api_key: None,
        auth: None,
        paths,
    };
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    let skills = SkillDiscovery::default();
    let mut sink = CapturingOutputSink::default();

    let output = runner::run_bash_mode_once(
        &config,
        &skills,
        runner::ProviderRunOptions {
            settings: Some(crate::config::Settings::default()),
            prompt: "!printf err >&2; exit 7",
            session: Some(&session),
            cwd: temp.path(),
            output_sink: Some(&mut sink),
            selected_primary_agent: None,
            cancellation: None,
            session_title_notifier: None,
            invocation_mode: crate::output::InvocationMode::Shell,
        },
    )
    .unwrap();

    assert_eq!(output.tool_results.len(), 1);
    assert!(!output.tool_results[0].success);
    assert_eq!(output.tool_results[0].metadata["exit_code"], 7);
    assert!(sink.outputs.iter().any(|event| matches!(event, OutputEvent::ToolResult { call, result, .. } if call.name == "bash" && result.metadata["exit_code"] == 7)));
    let events = session.read_events().unwrap();
    assert!(events.is_empty(), "events: {events:?}");
}

#[test]
fn bash_mode_hook_diagnostic_stays_transient_to_session() {
    let temp = tempfile::TempDir::new().unwrap();
    let paths = crate::config::McPaths::from_root(temp.path().join("mc"));
    let settings = crate::config::Settings {
        hooks: crate::config::HookSettings {
            enabled: true,
            before_tool: vec![crate::config::HookDefinition {
                label: Some("warn-hook".to_string()),
                command: "printf hookfail >&2; exit 2".to_string(),
                ..Default::default()
            }],
            ..Default::default()
        },
        ..Default::default()
    };
    let config = crate::config::EffectiveConfig {
        provider: Some(crate::providers::OPENAI_CODEX_PROVIDER.to_string()),
        model: Some("test-model".to_string()),
        no_color: false,
        file_autocomplete_respects_gitignore: true,
        custom_providers: std::collections::BTreeMap::new(),
        thinking_level: crate::thinking::ThinkingLevel::Default,
        api_key: None,
        auth: None,
        paths,
    };
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    let skills = SkillDiscovery::default();
    let mut sink = CapturingOutputSink::default();

    runner::run_bash_mode_once(
        &config,
        &skills,
        runner::ProviderRunOptions {
            settings: Some(settings),
            prompt: "!printf hi",
            session: Some(&session),
            cwd: temp.path(),
            output_sink: Some(&mut sink),
            selected_primary_agent: None,
            cancellation: None,
            session_title_notifier: None,
            invocation_mode: crate::output::InvocationMode::Shell,
        },
    )
    .unwrap();

    assert!(sink.outputs.iter().any(
        |event| matches!(event, OutputEvent::HookDiagnostic { diagnostic } if diagnostic.label == "warn-hook")
    ));
    let events = session.read_events().unwrap();
    assert!(events.is_empty(), "events: {events:?}");
}
