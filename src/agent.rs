use crate::{
    context::{
        compact_session, estimate_messages_tokens, session_context_block, ContextBudget,
        ContextCache, ContextCacheEntry,
    },
    instructions::{InstructionFile, InstructionSourceKind},
    providers::{
        ChatMessage, Provider, ProviderEvent, ProviderRequest, ProviderToolResult, ToolCall, Usage,
    },
    sessions::{Session, SessionEvent},
    skills::SkillDiscovery,
    tools::{ToolResult, ToolRuntime},
};
use serde_json::json;
use std::path::{Path, PathBuf};

pub const MAX_TOOL_ITERATIONS: usize = 8;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentSession {
    pub model: String,
    pub system_prompt: String,
    pub context_budget: ContextBudget,
    pub context_cache_dir: Option<PathBuf>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct AgentRunOutput {
    pub text: String,
    pub usage: Option<Usage>,
    pub tool_results: Vec<ToolResult>,
    pub stopped_after_tool_call: bool,
    pub max_tool_iterations_reached: bool,
}

impl AgentSession {
    pub fn new(
        model: impl Into<String>,
        instructions: &[InstructionFile],
        skills: &SkillDiscovery,
    ) -> Self {
        Self {
            model: model.into(),
            system_prompt: build_system_prompt(instructions, skills),
            context_budget: ContextBudget::default(),
            context_cache_dir: None,
        }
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

    pub fn run_print<P: Provider + ?Sized>(
        &self,
        provider: &P,
        prompt: &str,
    ) -> anyhow::Result<AgentRunOutput> {
        self.run_print_with_tools(provider, prompt, None, None, Path::new("."))
    }

    pub fn run_print_with_tools<P: Provider + ?Sized>(
        &self,
        provider: &P,
        prompt: &str,
        tools: Option<&ToolRuntime>,
        session: Option<&Session>,
        cwd: &Path,
    ) -> anyhow::Result<AgentRunOutput> {
        let mut messages = self.build_messages(prompt, session)?;
        self.ensure_context_fits(&mut messages, session, cwd)?;
        self.record_context_cache(&messages, session, cwd);
        if let Some(session) = session {
            let _ = session.append(&SessionEvent::new(
                "user_input",
                session.id.clone(),
                cwd.to_path_buf(),
                json!({"text": prompt}),
            ));
        }

        let mut output = AgentRunOutput::default();
        let mut conversation_items = Vec::new();
        let mut continuation_results = Vec::new();
        for iteration in 0..=MAX_TOOL_ITERATIONS {
            if iteration == MAX_TOOL_ITERATIONS && !continuation_results.is_empty() {
                output.stopped_after_tool_call = true;
                output.max_tool_iterations_reached = true;
                let message = format!(
                    "stopped after {MAX_TOOL_ITERATIONS} provider tool iterations to avoid an unbounded tool loop"
                );
                if !output.text.ends_with('\n') && !output.text.is_empty() {
                    output.text.push('\n');
                }
                output
                    .text
                    .push_str(&format!("[magi-code diagnostic: {message}]"));
                append_session_event(
                    session,
                    cwd,
                    "assistant_output",
                    json!({"text": output.text, "usage": output.usage}),
                );
                append_session_event(
                    session,
                    cwd,
                    "diagnostic",
                    json!({"level":"error", "message": message}),
                );
                break;
            }

            let request = ProviderRequest::new(self.model.clone(), messages.clone())
                .with_response_items(conversation_items.clone())
                .with_tool_results(continuation_results.clone());
            let mut tool_calls = Vec::new();
            let mut turn_response_items = Vec::new();
            provider.stream(request, &mut |event| match event {
                ProviderEvent::TextDelta(delta) => {
                    output.text.push_str(&delta);
                    append_session_event(session, cwd, "assistant_chunk", json!({"text": delta}));
                }
                ProviderEvent::Usage(usage) => output.usage = Some(usage),
                ProviderEvent::ToolCall(call) => {
                    append_tool_call_event(session, cwd, &call);
                    tool_calls.push(call);
                }
                ProviderEvent::ResponseItem(item) => turn_response_items.push(item),
                ProviderEvent::Done => {}
            })?;

            conversation_items.extend(turn_response_items);

            if tool_calls.is_empty() {
                append_session_event(
                    session,
                    cwd,
                    "assistant_output",
                    json!({"text": output.text, "usage": output.usage}),
                );
                break;
            }

            continuation_results = Vec::new();
            for call in tool_calls {
                if !has_function_call_item(&conversation_items, &call.id) {
                    conversation_items.push(function_call_item(&call));
                }
                let (provider_result, tool_result) = execute_tool_call(tools, session, cwd, call);
                conversation_items.push(function_call_output_item(&provider_result));
                output.tool_results.push(tool_result);
                continuation_results.push(provider_result);
            }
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
        append_session_event(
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
            "openai-codex",
            &self.model,
            &self.system_prompt,
            messages,
            &[],
        );
        let token_estimate = estimate_messages_tokens(messages);
        let status = match cache.read(&key) {
            Ok(Some(_)) => "hit",
            Ok(None) => {
                let _ = cache.write(&ContextCacheEntry {
                    key: key.clone(),
                    token_estimate,
                    messages: messages.to_vec(),
                });
                "miss_write"
            }
            Err(_) => "error",
        };
        append_session_event(
            session,
            cwd,
            "context_cache",
            json!({"status": status, "key": key, "token_estimate": token_estimate}),
        );
    }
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

fn execute_tool_call(
    tools: Option<&ToolRuntime>,
    session: Option<&Session>,
    cwd: &Path,
    call: ToolCall,
) -> (ProviderToolResult, ToolResult) {
    let result = tools.map_or_else(
        || ToolResult {
            tool_name: call.name.clone(),
            success: false,
            content: "tool runtime is not configured".to_string(),
            metadata: json!({"call_id": call.id.clone()}),
        },
        |tools| tools.dispatch(&call.name, call.arguments),
    );
    append_session_event(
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
    append_session_event(
        session,
        cwd,
        "tool_call",
        json!({"id": call.id.clone(), "name": call.name.clone(), "arguments": call.arguments.clone()}),
    );
}

fn append_session_event(
    session: Option<&Session>,
    cwd: &Path,
    event_type: &str,
    payload: serde_json::Value,
) {
    if let Some(session) = session {
        let _ = session.append(&SessionEvent::new(
            event_type,
            session.id.clone(),
            cwd.to_path_buf(),
            payload,
        ));
    }
}

pub fn build_system_prompt(instructions: &[InstructionFile], skills: &SkillDiscovery) -> String {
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
    use crate::skills::Skill;
    use serde_json::{json, Value};
    use std::{
        collections::BTreeMap,
        path::PathBuf,
        sync::{Arc, Mutex},
    };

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

        let output = agent.run_print(&provider, "say hi").unwrap();

        assert_eq!(output.text, "hello");
        assert!(!output.stopped_after_tool_call);
        assert_eq!(provider.requests().len(), 1);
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

        assert!(!output.stopped_after_tool_call);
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
            .with_parallel_subagents(move |arguments| {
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
    fn max_tool_iterations_stop_with_diagnostic() {
        let temp = tempfile::TempDir::new().unwrap();
        std::fs::write(temp.path().join("file.txt"), "hello").unwrap();
        let responses = (0..MAX_TOOL_ITERATIONS)
            .map(|index| vec![read_call(&format!("call_{index}")), ProviderEvent::Done])
            .collect::<Vec<_>>();
        let provider = ScriptedProvider::new(responses);
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        let tools = ToolRuntime::new(temp.path()).unwrap();
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default());

        let output = agent
            .run_print_with_tools(&provider, "loop", Some(&tools), Some(&session), temp.path())
            .unwrap();

        assert!(output.stopped_after_tool_call);
        assert!(output.max_tool_iterations_reached);
        assert_eq!(output.tool_results.len(), MAX_TOOL_ITERATIONS);
        assert_eq!(provider.requests().len(), MAX_TOOL_ITERATIONS);
        let events = session.read_events().unwrap();
        let diagnostic = events.last().unwrap();
        assert_eq!(diagnostic.event_type, "diagnostic");
        assert!(diagnostic.payload["message"]
            .as_str()
            .unwrap()
            .contains("stopped after 8"));
    }

    #[test]
    fn prompt_context_includes_compaction_summary() {
        let temp = tempfile::TempDir::new().unwrap();
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        session
            .append(&SessionEvent::new(
                "context_compaction",
                session.id.clone(),
                temp.path().to_path_buf(),
                json!({"summary":"summary line"}),
            ))
            .unwrap();
        session
            .append(&SessionEvent::new(
                "user_input",
                session.id.clone(),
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
    fn auto_compaction_runs_before_provider_when_threshold_exceeded() {
        let temp = tempfile::TempDir::new().unwrap();
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        session
            .append(&SessionEvent::new(
                "user_input",
                session.id.clone(),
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
                session.id.clone(),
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
