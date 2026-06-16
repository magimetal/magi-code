use super::*;
use crate::providers::{ChatMessage, Provider, ProviderToolResult};
use serde_json::json;
use std::sync::{Arc, Mutex};

#[derive(Debug, Default)]
struct CapturingTransport {
    chunks: Vec<String>,
    requests: Arc<Mutex<Vec<HttpRequest>>>,
}

impl CapturingTransport {
    fn with_chunks(chunks: Vec<String>) -> Self {
        Self {
            chunks,
            requests: Arc::new(Mutex::new(Vec::new())),
        }
    }

    fn requests(&self) -> Arc<Mutex<Vec<HttpRequest>>> {
        Arc::clone(&self.requests)
    }
}

impl HttpTransport for CapturingTransport {
    fn stream_json(
        &self,
        request: HttpRequest,
        on_chunk: &mut dyn FnMut(&str) -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        self.requests.lock().unwrap().push(request);
        for chunk in &self.chunks {
            on_chunk(chunk)?;
        }
        Ok(())
    }
}

#[test]
fn claude_code_api_key_headers_exclude_oauth_headers() {
    let provider = ClaudeCodeProvider::new(
        "sonnet",
        ClaudeCodeAuth::ApiKey {
            key: "test-key".to_string(),
        },
        CapturingTransport::default(),
    );
    let http = provider
        .build_http_request(&ProviderRequest::new(
            "ignored",
            vec![ChatMessage::user("hello")],
        ))
        .unwrap();

    assert_eq!(http.headers["x-api-key"], "test-key");
    assert!(!http.headers.contains_key("authorization"));
    assert!(http.headers["anthropic-beta"].contains("interleaved-thinking"));
    assert!(!http.headers["anthropic-beta"].contains("oauth-2025-04-20"));
}

#[test]
fn claude_code_oauth_headers_exclude_api_key_headers() {
    let oauth = auth::ClaudeOAuthCredential {
        access_token: "cc-token".to_string(),
        refresh_token: "cc-refresh".to_string(),
        expires_at_ms: Some(4102444800000),
        source: auth::ClaudeCredentialSource::Keychain,
        store: Arc::new(auth::ClaudeCodeCredentialStore::with_credentials_path(
            "/tmp/unused".into(),
        )),
    };
    let provider = ClaudeCodeProvider::new(
        "sonnet",
        ClaudeCodeAuth::OAuth(oauth),
        CapturingTransport::default(),
    );
    let http = provider
        .build_http_request(&ProviderRequest::new(
            "ignored",
            vec![ChatMessage::user("hello")],
        ))
        .unwrap();

    assert_eq!(http.headers["authorization"], "Bearer cc-token");
    assert_eq!(http.headers["x-app"], "cli");
    assert!(http.headers["user-agent"].starts_with("claude-cli/"));
    assert!(http.headers["anthropic-beta"].contains("claude-code-20250219"));
    assert!(http.headers["anthropic-beta"].contains("oauth-2025-04-20"));
    assert!(!http.headers.contains_key("x-api-key"));
}

#[test]
fn claude_code_body_has_identity_prefix_and_resolved_model_alias() {
    let provider = ClaudeCodeProvider::new(
        "sonnet",
        ClaudeCodeAuth::ApiKey {
            key: "test-key".to_string(),
        },
        CapturingTransport::default(),
    );
    let http = provider
        .build_http_request(&ProviderRequest::new(
            "ignored",
            vec![ChatMessage::system("sys"), ChatMessage::user("hello")],
        ))
        .unwrap();

    assert_eq!(http.body["model"], "claude-sonnet-4-5-20250929");
    assert!(
        http.body["system"]
            .as_str()
            .unwrap()
            .starts_with(body::CLAUDE_CODE_SYSTEM_PREFIX)
    );
    assert!(http.body["system"].as_str().unwrap().contains("\n\nsys"));
    assert_eq!(http.body["messages"][0]["role"], "user");
}

#[test]
fn claude_code_body_preserves_tool_continuation() {
    let provider = ClaudeCodeProvider::new(
        "haiku",
        ClaudeCodeAuth::ApiKey {
            key: "test-key".to_string(),
        },
        CapturingTransport::default(),
    );
    let request = ProviderRequest::new("ignored", vec![ChatMessage::user("hello")])
        .with_response_items(vec![json!({"type":"function_call","call_id":"call_1","name":"read","arguments":"{\"path\":\"a.txt\"}"})])
        .with_tool_results(vec![ProviderToolResult {
            call_id: "call_1".to_string(),
            tool_name: "read".to_string(),
            success: true,
            output: "file text".to_string(),
        }]);

    let http = provider.build_http_request(&request).unwrap();

    assert_eq!(http.body["model"], "claude-haiku-4-5-20251001");
    assert_eq!(http.body["messages"][1]["content"][0]["type"], "tool_use");
    assert_eq!(
        http.body["messages"][2]["content"][0]["type"],
        "tool_result"
    );
}

#[test]
fn claude_code_body_omits_tools_when_disabled() {
    let provider = ClaudeCodeProvider::new(
        "opus",
        ClaudeCodeAuth::ApiKey {
            key: "test-key".to_string(),
        },
        CapturingTransport::default(),
    );
    let http = provider
        .build_http_request(&ProviderRequest::new_without_tools(
            "ignored",
            vec![ChatMessage::user("hello")],
        ))
        .unwrap();

    assert_eq!(http.body["model"], "claude-opus-4-8");
    assert!(http.body.get("tools").is_none());
}

#[test]
fn claude_code_stream_uses_anthropic_parser_for_text_tool_usage_and_done() {
    let transport = CapturingTransport::with_chunks(vec![concat!(
        "data: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":2}}}\n\n",
        "data: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"text_delta\",\"text\":\"hi\"}}\n\n",
        "data: {\"type\":\"content_block_start\",\"index\":1,\"content_block\":{\"type\":\"tool_use\",\"id\":\"call_1\",\"name\":\"read\"}}\n\n",
        "data: {\"type\":\"content_block_delta\",\"index\":1,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"{\\\"path\\\":\\\"a.txt\\\"}\"}}\n\n",
        "data: {\"type\":\"content_block_stop\",\"index\":1}\n\n",
        "data: {\"type\":\"message_stop\"}\n\n"
    ).to_string()]);
    let requests = transport.requests();
    let provider = ClaudeCodeProvider::new(
        "sonnet",
        ClaudeCodeAuth::ApiKey {
            key: "test-key".to_string(),
        },
        transport,
    );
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

    assert_eq!(
        requests.lock().unwrap()[0].url,
        "https://api.anthropic.com/v1/messages"
    );
    assert!(events.contains(&ProviderEvent::TextDelta("hi".to_string())));
    assert!(events.iter().any(|event| matches!(event, ProviderEvent::ToolCall(call) if call.id == "call_1" && call.name == "read" && call.arguments == json!({"path":"a.txt"}))));
    assert!(events.contains(&ProviderEvent::Done));
}
