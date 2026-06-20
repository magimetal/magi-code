use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::mpsc;
use std::thread;

use eval_core::Agent;
use magi_code_evals::{AnthropicConfig, AnthropicProvider, MagiCodeAgent, PromptFixture};
use serde_json::{Value, json};

#[test]
fn magi_code_agent_returns_tool_calls_from_mocked_anthropic_sse() {
    let sse = concat!(
        "data: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":5}}}\n\n",
        "data: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"tool_use\",\"id\":\"toolu_read\",\"name\":\"read\",\"input\":{}}}\n\n",
        "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"{\\\"paths\\\":[\\\"Cargo.toml\\\"],\\\"offset\\\":1,\\\"limit\\\":40}\"}}\n\n",
        "data: {\"type\":\"content_block_stop\",\"index\":0}\n\n",
        "data: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"text_delta\",\"text\":\"I will read it.\"}}\n\n",
        "data: {\"type\":\"message_delta\",\"usage\":{\"output_tokens\":9}}\n\n",
        "data: {\"type\":\"message_stop\"}\n\n"
    );
    let (url, received) = spawn_mock_anthropic_server(sse);
    let fixture = PromptFixture {
        system_prompt: "system prompt".to_owned(),
        tool_schemas: json!([{
            "name": "read",
            "description": "read files",
            "input_schema": {"type": "object"}
        }]),
    };
    let provider = AnthropicProvider::new(
        AnthropicConfig::new("claude-test", "test-api-key").with_base_url(url),
    );
    let agent = MagiCodeAgent::anthropic_with_provider(fixture, provider);

    let artifacts = agent.run("Read Cargo.toml lines 1-40").expect("agent run");

    assert_eq!(artifacts.tool_calls.len(), 1);
    assert_eq!(artifacts.tool_calls[0].name, "read");
    assert_eq!(artifacts.tool_calls[0].args["paths"][0], "Cargo.toml");
    assert_eq!(artifacts.tool_calls[0].args["offset"], 1);
    assert_eq!(artifacts.tool_calls[0].args["limit"], 40);
    assert_eq!(artifacts.final_text.as_deref(), Some("I will read it."));
    assert_eq!(artifacts.tokens, Some(14));

    let request = received.recv().expect("captured request");
    assert!(request.contains("POST /v1/messages HTTP/1.1"));
    assert!(request.contains("x-api-key: test-api-key"));
    assert!(request.contains("anthropic-version: 2023-06-01"));
    assert!(request.contains("accept: text/event-stream"));
    let body = request_body_json(&request);
    assert_eq!(body["model"], "claude-test");
    assert_eq!(body["system"], "system prompt");
    assert_eq!(body["messages"][0]["role"], "user");
    assert_eq!(body["messages"][0]["content"], "Read Cargo.toml lines 1-40");
    assert_eq!(body["tools"][0]["name"], "read");
}

fn spawn_mock_anthropic_server(sse: &'static str) -> (String, mpsc::Receiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock server");
    let addr = listener.local_addr().expect("local addr");
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let (mut stream, _) = listener.accept().expect("accept request");
        let mut buffer = [0_u8; 16 * 1024];
        let bytes = stream.read(&mut buffer).expect("read request");
        let request = String::from_utf8_lossy(&buffer[..bytes]).into_owned();
        tx.send(request).expect("send request");
        let response = format!(
            "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\ncontent-length: {}\r\n\r\n{}",
            sse.len(),
            sse
        );
        stream
            .write_all(response.as_bytes())
            .expect("write response");
    });
    (format!("http://{addr}/v1/messages"), rx)
}

fn request_body_json(request: &str) -> Value {
    let body = request
        .split("\r\n\r\n")
        .nth(1)
        .expect("request body separator");
    serde_json::from_str(body).expect("request JSON body")
}
