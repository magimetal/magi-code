use super::*;
use crate::providers::{ChatMessage, Provider, ProviderToolResult, ToolCall, Usage};
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
};

enum ScriptStep {
    Chunks(Vec<&'static str>),
    Error(anyhow::Error),
}

struct ScriptedTransport {
    steps: Mutex<VecDeque<ScriptStep>>,
    attempts: Arc<Mutex<usize>>,
}

impl ScriptedTransport {
    fn new(steps: Vec<ScriptStep>) -> Self {
        Self {
            steps: Mutex::new(steps.into()),
            attempts: Arc::new(Mutex::new(0)),
        }
    }

    fn attempts_handle(&self) -> Arc<Mutex<usize>> {
        Arc::clone(&self.attempts)
    }
}

impl HttpTransport for ScriptedTransport {
    fn stream_json(
        &self,
        request: HttpRequest,
        on_chunk: &mut dyn FnMut(&str) -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        // ponytail: test transport delegates cancellable path; cancellation ceiling is chunk-boundary polling.
        self.stream_json_cancellable(request, &AgentCancellation::default(), on_chunk)
    }

    fn stream_json_cancellable(
        &self,
        _request: HttpRequest,
        cancellation: &AgentCancellation,
        on_chunk: &mut dyn FnMut(&str) -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        cancellation.check()?;
        *self.attempts.lock().unwrap() += 1;
        match self.steps.lock().unwrap().pop_front().unwrap() {
            ScriptStep::Chunks(chunks) => {
                for chunk in chunks {
                    cancellation.check()?;
                    on_chunk(chunk)?;
                }
                Ok(())
            }
            ScriptStep::Error(error) => Err(error),
        }
    }
    fn stream_json_cancellable_with_semantic_deadline(
        &self,
        request: HttpRequest,
        cancellation: &AgentCancellation,
        _semantic_deadline: &std::sync::atomic::AtomicU64,
        on_chunk: &mut dyn FnMut(&str) -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        self.stream_json_cancellable(request, cancellation, on_chunk)
    }
}

fn retryable_503_error() -> anyhow::Error {
    crate::providers::error::ProviderError::http_status(
        503,
        "provider request failed for https://api.anthropic.com/v1/messages with status 503 Service Unavailable: upstream overloaded",
    )
    .into()
}

#[derive(Default)]
struct CapturingTransport {
    chunks: Vec<String>,
}

impl HttpTransport for CapturingTransport {
    fn stream_json(
        &self,
        request: HttpRequest,
        on_chunk: &mut dyn FnMut(&str) -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        // ponytail: test transport delegates cancellable path; cancellation ceiling is chunk-boundary polling.
        self.stream_json_cancellable(request, &AgentCancellation::default(), on_chunk)
    }

    fn stream_json_cancellable(
        &self,
        _request: HttpRequest,
        cancellation: &AgentCancellation,
        on_chunk: &mut dyn FnMut(&str) -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        for chunk in &self.chunks {
            cancellation.check()?;
            on_chunk(chunk)?;
        }
        Ok(())
    }
    fn stream_json_cancellable_with_semantic_deadline(
        &self,
        request: HttpRequest,
        cancellation: &AgentCancellation,
        _semantic_deadline: &std::sync::atomic::AtomicU64,
        on_chunk: &mut dyn FnMut(&str) -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        self.stream_json_cancellable(request, cancellation, on_chunk)
    }
}

#[test]
fn anthropic_request_encodes_high_and_max_thinking_with_budget_below_max_tokens() {
    let high = AnthropicProvider::new("claude-test", "secret", CapturingTransport::default())
        .with_max_output_tokens(Some(20_000))
        .with_thinking_level(ThinkingLevel::High)
        .build_http_request(&ProviderRequest::new(
            "ignored",
            vec![ChatMessage::user("hello")],
        ));
    assert_eq!(
        high.body["thinking"],
        json!({"type":"enabled","budget_tokens":16_384})
    );

    let max = AnthropicProvider::new("claude-test", "secret", CapturingTransport::default())
        .with_max_output_tokens(Some(16_000))
        .with_thinking_level(ThinkingLevel::Max)
        .build_http_request(&ProviderRequest::new(
            "ignored",
            vec![ChatMessage::user("hello")],
        ));
    assert_eq!(max.body["thinking"]["budget_tokens"], 15_999);
}

#[test]
fn anthropic_request_encodes_adaptive_thinking_for_current_effort_models() {
    for model in [
        "claude-fable-5-1",
        "claude-mythos-5-1",
        "claude-opus-4-8",
        "claude-opus-4-7",
        "claude-opus-4-9",
        "claude-opus-5",
        "claude-sonnet-5",
        "claude-sonnet-6",
    ] {
        let http = AnthropicProvider::new(model, "secret", CapturingTransport::default())
            .with_thinking_level(ThinkingLevel::Max)
            .build_http_request(&ProviderRequest::new(
                "ignored",
                vec![ChatMessage::user("hello")],
            ));
        assert_eq!(http.body["thinking"], json!({"type":"adaptive"}), "{model}");
        assert_eq!(
            http.body["output_config"],
            json!({"effort":"max"}),
            "{model}"
        );
    }
}

#[test]
fn anthropic_request_keeps_manual_thinking_for_extended_thinking_models() {
    for model in ["claude-haiku-4-5", "claude-sonnet-4-5", "claude-opus-4-6"] {
        let http = AnthropicProvider::new(model, "secret", CapturingTransport::default())
            .with_max_output_tokens(Some(20_000))
            .with_thinking_level(ThinkingLevel::High)
            .build_http_request(&ProviderRequest::new(
                "ignored",
                vec![ChatMessage::user("hello")],
            ));
        assert_eq!(
            http.body["thinking"],
            json!({"type":"enabled","budget_tokens":16_384}),
            "{model}"
        );
        assert!(http.body.get("output_config").is_none(), "{model}");
    }
}

#[test]
fn anthropic_request_omits_thinking_for_default_level() {
    let provider = AnthropicProvider::new("claude-test", "secret", CapturingTransport::default())
        .with_thinking_level(ThinkingLevel::Default);
    let http = provider.build_http_request(&ProviderRequest::new(
        "ignored",
        vec![ChatMessage::user("hello")],
    ));

    assert!(http.body.get("thinking").is_none());
}

#[test]
fn anthropic_request_construction_targets_messages_endpoint() {
    let provider = AnthropicProvider::new("claude-test", "secret", CapturingTransport::default());
    let http = provider.build_http_request(&ProviderRequest::new(
        "ignored",
        vec![ChatMessage::user("hello")],
    ));
    assert_eq!(http.method, "POST");
    assert_eq!(http.url, ANTHROPIC_MESSAGES_URL);
    assert_eq!(http.body["model"], "claude-test");
    assert_eq!(http.body["max_tokens"], DEFAULT_MAX_TOKENS);
    assert_eq!(http.body["stream"], true);
}

#[test]
fn anthropic_request_uses_configured_max_output_tokens_when_provided() {
    let provider = AnthropicProvider::new("claude-test", "secret", CapturingTransport::default())
        .with_max_output_tokens(Some(8192));
    let http = provider.build_http_request(&ProviderRequest::new(
        "ignored",
        vec![ChatMessage::user("hello")],
    ));

    assert_eq!(http.body["max_tokens"], 8192);
}

#[test]
fn anthropic_request_default_omits_cache_control() {
    let body = anthropic_messages_body(
        "claude-test",
        &ProviderRequest::new("ignored", vec![ChatMessage::user("hello")]),
        None,
    );

    assert!(body.get("cache_control").is_none());
}

#[test]
fn anthropic_request_one_hour_cache_control_emits_ttl() {
    let provider = AnthropicProvider::new("claude-test", "secret", CapturingTransport::default())
        .with_cache_ttl(Some(AnthropicCacheTtl::OneHour));
    let http = provider.build_http_request(&ProviderRequest::new(
        "ignored",
        vec![ChatMessage::user("hello")],
    ));

    assert_eq!(
        http.body["cache_control"],
        json!({"type":"ephemeral","ttl":"1h"})
    );
    assert!(!http.headers.contains_key("anthropic-beta"));
}

#[test]
fn anthropic_request_uses_x_api_key_and_anthropic_version_headers() {
    let provider = AnthropicProvider::new("claude-test", "secret", CapturingTransport::default());
    let http = provider.build_http_request(&ProviderRequest::new(
        "ignored",
        vec![ChatMessage::user("hello")],
    ));
    assert_eq!(http.headers["x-api-key"], "secret");
    assert_eq!(http.headers["anthropic-version"], ANTHROPIC_VERSION);
    assert_eq!(http.headers["accept"], "text/event-stream");
    assert!(!http.headers.contains_key("authorization"));
}

#[test]
fn anthropic_request_moves_system_to_top_level_system() {
    let body = anthropic_messages_body(
        "claude-test",
        &ProviderRequest::new(
            "ignored",
            vec![ChatMessage::system("sys"), ChatMessage::user("hello")],
        ),
        None,
    );
    assert_eq!(body["system"], "sys");
    assert_eq!(body["messages"][0]["role"], "user");
}

#[test]
fn anthropic_request_converts_tools_to_input_schema() {
    let body = anthropic_messages_body(
        "claude-test",
        &ProviderRequest::new("ignored", vec![ChatMessage::user("hello")]),
        None,
    );
    assert_eq!(body["tools"][0]["name"], "read");
    assert!(body["tools"][0].get("input_schema").is_some());
    assert!(body["tools"][0].get("parameters").is_none());
}
#[test]
fn anthropic_static_tool_cache_matches_uncached_transform_for_both_variants() {
    for include_subagents in [true, false] {
        let request = ProviderRequest::new("ignored", vec![ChatMessage::user("hello")])
            .with_subagents_tool_enabled(include_subagents);
        let body = anthropic_messages_body("claude-test", &request, None);
        let expected =
            anthropic_tools_json(mvp_tool_definitions_json_with_subagents(include_subagents));

        assert_eq!(body["tools"], expected);
    }
}

#[test]
fn anthropic_request_appends_dynamic_mcp_tools() {
    let request = ProviderRequest::new("ignored", vec![ChatMessage::user("hello")])
        .with_dynamic_tool_definitions(vec![json!({
            "type":"function",
            "name":"mcp__mock__echo",
            "description":"Echo",
            "parameters":{"type":"object","properties":{"text":{"type":"string"}}}
        })]);
    let body = anthropic_messages_body("claude-test", &request, None);
    let tool = body["tools"].as_array().unwrap().last().unwrap();
    assert_eq!(tool["name"], "mcp__mock__echo");
    assert_eq!(tool["input_schema"]["properties"]["text"]["type"], "string");
    assert!(tool.get("parameters").is_none());
}

#[test]
fn anthropic_request_converts_canonical_function_call_and_tool_result() {
    let request = ProviderRequest::new("ignored", vec![ChatMessage::user("hello")])
        .with_response_items(vec![json!({"type":"function_call","call_id":"call_1","name":"read","arguments":"{\"path\":\"a.txt\"}"})])
        .with_tool_results(vec![ProviderToolResult { call_id: "call_1".into(), tool_name: "read".into(), success: false, output: "boom".into(), skill_reads: Vec::new() }]);
    let body = anthropic_messages_body("claude-test", &request, None);
    assert_eq!(body["messages"][1]["content"][0]["type"], "tool_use");
    assert_eq!(
        body["messages"][1]["content"][0]["input"],
        json!({"path":"a.txt"})
    );
    assert_eq!(body["messages"][2]["content"][0]["type"], "tool_result");
    assert_eq!(body["messages"][2]["content"][0]["content"], "boom");
    assert_eq!(body["messages"][2]["content"][0]["is_error"], true);
}
#[test]
fn anthropic_request_orders_tool_results_before_interleaved_context_text() {
    let request = ProviderRequest::from_conversation(
        "claude-test",
        vec![
            ProviderConversationItem::Message(ChatMessage::user("hello")),
            ProviderConversationItem::ResponseItem(
                json!({"type":"function_call","call_id":"call_1","name":"read","arguments":{}}),
            ),
            ProviderConversationItem::ResponseItem(
                json!({"type":"function_call","call_id":"call_2","name":"grep","arguments":{}}),
            ),
            ProviderConversationItem::ToolResult(ProviderToolResult {
                call_id: "call_1".into(),
                tool_name: "read".into(),
                success: true,
                output: "one".into(),
                skill_reads: Vec::new(),
            }),
            ProviderConversationItem::Message(ChatMessage::user("context nudge")),
            ProviderConversationItem::ToolResult(ProviderToolResult {
                call_id: "call_2".into(),
                tool_name: "grep".into(),
                success: true,
                output: "two".into(),
                skill_reads: Vec::new(),
            }),
            ProviderConversationItem::Message(ChatMessage::user("Continue")),
        ],
    );
    let body = anthropic_messages_body("claude-test", &request, None);
    assert_eq!(
        body["messages"][2]["content"],
        json!([
            {"type":"tool_result","tool_use_id":"call_1","content":"one","is_error":false},
            {"type":"tool_result","tool_use_id":"call_2","content":"two","is_error":false},
            {"type":"text","text":"context nudge"},
            {"type":"text","text":"Continue"}
        ])
    );
}
#[test]
fn anthropic_request_preserves_raw_tool_result_output_verbatim() {
    let raw_output = "stdout:\n-old line\n+new line\n\nstderr:\n";
    let request = ProviderRequest::new("ignored", vec![ChatMessage::user("hello")])
        .with_response_items(vec![json!({
            "type": "function_call",
            "call_id": "call_1",
            "name": "shell",
            "arguments": "{}"
        })])
        .with_tool_results(vec![ProviderToolResult {
            call_id: "call_1".into(),
            tool_name: "shell".into(),
            success: true,
            output: raw_output.to_string(),
            skill_reads: Vec::new(),
        }]);

    let body = anthropic_messages_body("claude-test", &request, None);

    assert_eq!(
        body["messages"][2]["content"][0]["content"].as_str(),
        Some(raw_output)
    );
}

#[test]
fn anthropic_request_preserves_thinking_blocks_before_tool_use_for_continuation() {
    let request = ProviderRequest::new("ignored", vec![ChatMessage::user("hello")])
        .with_response_items(vec![
            json!({"type":"thinking","thinking":"kept private","signature":"sig_1"}),
            json!({"type":"redacted_thinking","data":"encrypted_1"}),
            json!({"type":"function_call","call_id":"call_1","name":"read","arguments":"{\"path\":\"a.txt\"}"}),
        ])
        .with_tool_results(vec![ProviderToolResult {
            call_id: "call_1".into(),
            tool_name: "read".into(),
            success: true,
            output: "file text".into(),
            skill_reads: Vec::new(),
        }]);
    let body = anthropic_messages_body("claude-test", &request, None);

    let assistant_content = body["messages"][1]["content"].as_array().unwrap();
    assert_eq!(
        assistant_content[0],
        json!({"type":"thinking","thinking":"kept private","signature":"sig_1"})
    );
    assert_eq!(
        assistant_content[1],
        json!({"type":"redacted_thinking","data":"encrypted_1"})
    );
    assert_eq!(assistant_content[2]["type"], "tool_use");
    assert_eq!(assistant_content[2]["id"], "call_1");
    assert_eq!(body["messages"][2]["content"][0]["type"], "tool_result");
}

#[test]
fn anthropic_request_failed_tool_result_empty_output_uses_fallback() {
    let request = ProviderRequest::new("ignored", vec![ChatMessage::user("hello")])
        .with_response_items(vec![
            json!({"type":"function_call","call_id":"call_1","name":"grep","arguments":"{}"}),
        ])
        .with_tool_results(vec![ProviderToolResult {
            call_id: "call_1".into(),
            tool_name: "grep".into(),
            success: false,
            output: "".into(),
            skill_reads: Vec::new(),
        }]);
    let body = anthropic_messages_body("claude-test", &request, None);

    assert_eq!(body["messages"][2]["content"][0]["type"], "tool_result");
    assert_eq!(
        body["messages"][2]["content"][0]["content"],
        "Tool failed with no output."
    );
    assert_eq!(body["messages"][2]["content"][0]["is_error"], true);
}

#[test]
fn anthropic_request_successful_tool_result_empty_output_stays_empty() {
    let request = ProviderRequest::new("ignored", vec![ChatMessage::user("hello")])
        .with_response_items(vec![
            json!({"type":"function_call","call_id":"call_1","name":"grep","arguments":"{}"}),
        ])
        .with_tool_results(vec![ProviderToolResult {
            call_id: "call_1".into(),
            tool_name: "grep".into(),
            success: true,
            output: "".into(),
            skill_reads: Vec::new(),
        }]);
    let body = anthropic_messages_body("claude-test", &request, None);

    assert_eq!(body["messages"][2]["content"][0]["type"], "tool_result");
    assert_eq!(body["messages"][2]["content"][0]["content"], "");
    assert_eq!(body["messages"][2]["content"][0]["is_error"], false);
}

#[test]
fn anthropic_request_omits_tools_when_disabled() {
    let body = anthropic_messages_body(
        "claude-test",
        &ProviderRequest::new_without_tools("ignored", vec![ChatMessage::user("hello")]),
        None,
    );
    assert!(body.get("tools").is_none());
}

#[test]
fn anthropic_request_omits_tools_when_all_tools_filtered() {
    let disabled = crate::tools::MVP_TOOL_CAPABILITIES
        .iter()
        .map(|tool| tool.canonical_name().to_string())
        .collect::<Vec<_>>();
    let request = ProviderRequest::new("ignored", vec![ChatMessage::user("hello")])
        .with_disabled_tool_names(disabled);
    let body = anthropic_messages_body("claude-test", &request, None);

    assert!(body.get("tools").is_none());
}

#[test]
fn anthropic_stream_parser_emits_text_usage_and_done() {
    let transport = CapturingTransport { chunks: vec![concat!(
        "data: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_1\",\"type\":\"message\",\"role\":\"assistant\",\"content\":[],\"model\":\"claude-test\",\"stop_reason\":null,\"stop_sequence\":null,\"usage\":{\"input_tokens\":2,\"cache_read_input_tokens\":5}}}\n\n",
        "data: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"text_delta\",\"text\":\"hi\"}}\n\n",
        "data: {\"type\":\"message_delta\",\"usage\":{\"output_tokens\":3,\"cache_creation_input_tokens\":7}}\n\n",
        "data: {\"type\":\"message_stop\"}\n\n"
    ).to_string()] };
    let provider = AnthropicProvider::new("claude-test", "secret", transport);
    let mut events = Vec::new();
    provider
        .stream(
            ProviderRequest::new("ignored", vec![ChatMessage::user("hello")]),
            &mut |event| {
                events.push(event);
                Ok(())
            },
        )
        .unwrap();
    assert!(events.contains(&ProviderEvent::TextDelta("hi".to_string())));
    assert!(events.contains(&ProviderEvent::UsageObserved(
        crate::providers::stream::UsageObservation {
            usage: Usage {
                input: 2,
                output: 0,
                total: 7,
                cache_read: 5,
                ..Usage::default()
            },
            presence: crate::providers::stream::UsagePresence {
                input: true,
                cache_read: true,
                ..Default::default()
            },
        }
    )));
    assert!(events.contains(&ProviderEvent::UsageObserved(
        crate::providers::stream::UsageObservation {
            usage: Usage {
                input: 2,
                output: 3,
                total: 17,
                cache_read: 5,
                cache_write: 7,
                ..Usage::default()
            },
            presence: crate::providers::stream::UsagePresence {
                output: true,
                cache_write: true,
                ..Default::default()
            },
        }
    )));
    assert!(events.contains(&ProviderEvent::Done));
}

#[test]
fn anthropic_stream_parser_emits_tool_call_after_input_json_complete() {
    let transport = CapturingTransport { chunks: vec![concat!(
        "data: {\"type\":\"content_block_start\",\"index\":1,\"content_block\":{\"type\":\"tool_use\",\"id\":\"call_1\",\"name\":\"read\"}}\n\n",
        "data: {\"type\":\"content_block_delta\",\"index\":1,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"{\\\"path\\\":\"}}\n\n",
        "data: {\"type\":\"content_block_delta\",\"index\":1,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"\\\"a.txt\\\"}\"}}\n\n",
        "data: {\"type\":\"content_block_stop\",\"index\":1}\n\n",
        "data: {\"type\":\"message_stop\"}\n\n"
    ).to_string()] };
    let provider = AnthropicProvider::new("claude-test", "secret", transport);
    let mut events = Vec::new();
    provider
        .stream(
            ProviderRequest::new("ignored", vec![ChatMessage::user("hello")]),
            &mut |event| {
                events.push(event);
                Ok(())
            },
        )
        .unwrap();
    assert!(events.contains(&ProviderEvent::ResponseItem(json!({"type":"function_call","call_id":"call_1","name":"read","arguments":"{\"path\":\"a.txt\"}","status":"completed"}))));
    assert!(events.contains(&ProviderEvent::ToolCall(ToolCall {
        id: "call_1".into(),
        name: "read".into(),
        arguments: json!({"path":"a.txt"})
    })));
}

#[test]
fn anthropic_provider_retries_retryable_http_status_before_events() {
    let transport = ScriptedTransport::new(vec![
        ScriptStep::Error(retryable_503_error()),
        ScriptStep::Chunks(vec!["data: {\"type\":\"message_stop\"}\n\n"]),
    ]);
    let attempts = transport.attempts_handle();
    let provider = AnthropicProvider::new("claude-test", "secret", transport);
    let mut events = Vec::new();

    provider
        .stream(
            ProviderRequest::new("ignored", vec![ChatMessage::user("hello")]),
            &mut |event| {
                events.push(event);
                Ok(())
            },
        )
        .unwrap();

    assert_eq!(*attempts.lock().unwrap(), 2);
    assert_eq!(events, vec![ProviderEvent::Done]);
}

#[test]
fn anthropic_model_catalog_request_uses_models_endpoint_and_headers() {
    let provider = AnthropicProvider::new("claude-test", "secret", CapturingTransport::default());
    let http = provider.build_model_catalog_request();
    assert_eq!(http.method, "GET");
    assert_eq!(http.url, format!("{ANTHROPIC_MODELS_URL}?limit=1000"));
    assert_eq!(http.headers["x-api-key"], "secret");
    assert_eq!(http.headers["accept"], "application/json");
}

#[test]
fn anthropic_model_catalog_parser_maps_model_info_and_thinking_contract() {
    let entries = parse_anthropic_model_catalog_response(r#"{"data":[{"id":"claude-fable-5-1","display_name":"Claude Fable","max_input_tokens":1000000,"max_tokens":128000},{"id":""}]}"#).unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].id, "anthropic/claude-fable-5-1");
    assert_eq!(entries[0].display_name.as_deref(), Some("Claude Fable"));
    assert_eq!(entries[0].context_window, Some(1_000_000));
    assert_eq!(entries[0].max_output_tokens, Some(128_000));
    assert_eq!(
        entries[0].reasoning_efforts,
        Some(ThinkingLevel::HIGH_MAX.to_vec())
    );
    assert_eq!(entries[0].supports_reasoning, Some(true));
}
