use super::*;
use crate::providers::{HttpResponseMetadata, OpenAiCodexProvider, ReqwestHttpTransport};
use std::{
    collections::BTreeMap,
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
};

struct LocalCodexTransport {
    url: String,
}
impl HttpTransport for LocalCodexTransport {
    fn stream_json(
        &self,
        request: HttpRequest,
        on_chunk: &mut dyn FnMut(&str) -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        self.stream_json_cancellable(request, &AgentCancellation::default(), on_chunk)
    }
    fn stream_json_cancellable(
        &self,
        request: HttpRequest,
        cancellation: &AgentCancellation,
        on_chunk: &mut dyn FnMut(&str) -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        self.stream_json_cancellable_with_semantic_deadline(
            request,
            cancellation,
            &AtomicU64::new(0),
            on_chunk,
        )
    }
    fn stream_json_cancellable_with_semantic_deadline(
        &self,
        request: HttpRequest,
        cancellation: &AgentCancellation,
        deadline: &AtomicU64,
        on_chunk: &mut dyn FnMut(&str) -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        self.stream_json_cancellable_with_response_metadata(
            request,
            cancellation,
            deadline,
            &mut |_| {},
            on_chunk,
        )
    }
    fn stream_json_cancellable_with_response_metadata(
        &self,
        mut request: HttpRequest,
        cancellation: &AgentCancellation,
        deadline: &AtomicU64,
        on_metadata: &mut dyn FnMut(HttpResponseMetadata),
        on_chunk: &mut dyn FnMut(&str) -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        // Only the test transport redirects; exercise actual reqwest header handling.
        request.url.clone_from(&self.url);
        ReqwestHttpTransport.stream_json_cancellable_with_response_metadata(
            request,
            cancellation,
            deadline,
            on_metadata,
            on_chunk,
        )
    }
}

#[test]
fn codex_affinity_survives_retry_and_tool_continuation_but_not_new_turns_or_children() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let url = format!("http://{}/responses", listener.local_addr().unwrap());
    let server = std::thread::spawn(move || {
        let deadline = std::time::Instant::now() + Duration::from_secs(15);
        let mut captured = Vec::new();
        for index in 0..5 {
            let (mut socket, _) = loop {
                match listener.accept() {
                    Ok(socket) => break socket,
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        assert!(
                            std::time::Instant::now() < deadline,
                            "request {index} missing"
                        );
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    Err(error) => panic!("{error}"),
                }
            };
            // Accepted sockets inherit nonblocking mode on macOS.
            socket.set_nonblocking(false).unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut reader = BufReader::new(socket.try_clone().unwrap());
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            let mut headers = BTreeMap::new();
            loop {
                line.clear();
                reader.read_line(&mut line).unwrap();
                if line == "\r\n" {
                    break;
                }
                let (name, value) = line.trim().split_once(':').unwrap();
                headers.insert(name.to_ascii_lowercase(), value.trim().to_string());
            }
            let size: usize = headers["content-length"].parse().unwrap();
            assert!(size < 2 * 1024 * 1024);
            let mut bytes = vec![0; size];
            reader.read_exact(&mut bytes).unwrap();
            captured.push((
                headers,
                serde_json::from_slice::<serde_json::Value>(&bytes).unwrap(),
            ));
            let body = if index == 0 {
                "busy".to_string()
            } else {
                let event = if index == 1 {
                    json!({"type":"response.output_item.done","item":{"type":"function_call","call_id":"read-source","name":"read","arguments":"{\"paths\":[\"file.txt\"]}"}})
                } else {
                    json!({"type":"response.output_text.delta","delta":"Finished."})
                };
                format!(
                    "data: {event}\n\ndata: {}\n\n",
                    json!({"type":"response.completed","response":{"model":"fixture-model","usage":{"input_tokens":4096,"output_tokens":10,"input_tokens_details":{"cached_tokens":3072}}}})
                )
            };
            let status = if index == 0 {
                "503 Service Unavailable"
            } else {
                "200 OK"
            };
            let token = if index == 0 {
                "opaque-routing-one"
            } else {
                "do-not-replace-first-token"
            };
            write!(socket, "HTTP/1.1 {status}\r\ncontent-type: text/event-stream\r\ncontent-length: {}\r\nx-codex-turn-state: {token}\r\nx-request-id: fixture-{index}\r\nconnection: close\r\n\r\n{body}", body.len()).unwrap();
        }
        captured
    });
    let temp = tempfile::tempdir().unwrap();
    std::fs::write(temp.path().join("file.txt"), "private source material").unwrap();
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    let child = manager.create().unwrap();
    let tools = ToolRuntime::new(temp.path()).unwrap();
    let agent = AgentSession::from_system_prompt(
        "private instruction material".into(),
        AgentSessionConfig::for_model("fixture-model"),
    )
    .with_provider_id("openai-codex");
    let provider = OpenAiCodexProvider::new(
        "fixture-model",
        "fixture-credential",
        Some("fixture-account".into()),
        LocalCodexTransport { url },
    );
    for (session, mode) in [
        (&session, InvocationMode::MissionControl),
        (&session, InvocationMode::MissionControl),
        (&child, InvocationMode::Subagent),
    ] {
        agent
            .run_print_with_tools_streaming_output_cancellable_untracked(
                &provider,
                AgentRunRequest {
                    session: Some(session),
                    tools: Some(&tools),
                    invocation_mode: mode,
                    agent_id: Some("generalist".to_string()),
                    semantic_progress_timeout: Some(Duration::from_secs(5)),
                    ..run_request("Inspect the file and report.", temp.path())
                },
                None,
                false,
                Arc::new(AtomicU64::new(0)),
            )
            .unwrap();
    }
    let captured = server.join().unwrap();
    for index in [0, 3, 4] {
        assert!(!captured[index].0.contains_key("x-codex-turn-state"));
    }
    for index in [1, 2] {
        assert_eq!(
            captured[index].0["x-codex-turn-state"],
            "opaque-routing-one"
        );
    }
    let identity = expected_prompt_cache_key_for_session_id(session.id());
    for (headers, body) in &captured[..4] {
        assert_eq!(headers["session-id"], identity);
        assert_eq!(headers["thread-id"], identity);
        assert_eq!(body["prompt_cache_key"], identity);
    }
    assert_ne!(captured[4].0["session-id"], identity);
    let events = session.read_events().unwrap();
    let traces = events
        .iter()
        .filter(|e| e.event_type == "provider_stream_trace")
        .collect::<Vec<_>>();
    assert_eq!(traces.len(), 4);
    let cache = |index: usize| &traces[index].payload["response_identity"]["cache"];
    assert_eq!(
        cache(0)["previous_prefix_unchanged"],
        serde_json::Value::Null
    );
    assert_eq!(cache(1)["previous_prefix_unchanged"], true); // identical retry
    assert_eq!(cache(2)["previous_prefix_unchanged"], true); // appended tool result
    assert_eq!(cache(1)["turn_state_sent"], true);
    assert_eq!(cache(0)["turn_id"], cache(2)["turn_id"]);
    assert_ne!(cache(0)["turn_id"], cache(3)["turn_id"]);
    assert_eq!(
        cache(3)["previous_prefix_unchanged"],
        serde_json::Value::Null
    );
    assert_eq!(traces[2].payload["request_sequence"], 1);
    let evidence =
        serde_json::to_string(&traces.iter().map(|e| &e.payload).collect::<Vec<_>>()).unwrap();
    for secret in [
        "opaque-routing-one",
        "do-not-replace-first-token",
        "private source material",
        "private instruction material",
        "fixture-credential",
    ] {
        assert!(!evidence.contains(secret));
    }
}

type HeaderSteps = std::collections::VecDeque<(Option<String>, bool)>;

#[derive(Clone)]
struct HeaderScript {
    requests: Arc<Mutex<Vec<HttpRequest>>>,
    steps: Arc<Mutex<HeaderSteps>>,
}
impl HttpTransport for HeaderScript {
    fn stream_json(
        &self,
        request: HttpRequest,
        on_chunk: &mut dyn FnMut(&str) -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        self.stream_json_cancellable(request, &AgentCancellation::default(), on_chunk)
    }
    fn stream_json_cancellable(
        &self,
        request: HttpRequest,
        cancellation: &AgentCancellation,
        on_chunk: &mut dyn FnMut(&str) -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        self.stream_json_cancellable_with_semantic_deadline(
            request,
            cancellation,
            &AtomicU64::new(0),
            on_chunk,
        )
    }
    fn stream_json_cancellable_with_semantic_deadline(
        &self,
        request: HttpRequest,
        cancellation: &AgentCancellation,
        deadline: &AtomicU64,
        on_chunk: &mut dyn FnMut(&str) -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        self.stream_json_cancellable_with_response_metadata(
            request,
            cancellation,
            deadline,
            &mut |_| {},
            on_chunk,
        )
    }
    fn stream_json_cancellable_with_response_metadata(
        &self,
        request: HttpRequest,
        cancellation: &AgentCancellation,
        _deadline: &AtomicU64,
        on_metadata: &mut dyn FnMut(HttpResponseMetadata),
        on_chunk: &mut dyn FnMut(&str) -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        cancellation.check()?;
        self.requests.lock().unwrap().push(request);
        let (codex_turn_state, expired) = self
            .steps
            .lock()
            .unwrap()
            .pop_front()
            .expect("unexpected request");
        on_metadata(HttpResponseMetadata {
            request_id: None,
            codex_turn_state,
        });
        if expired {
            return Err(crate::providers::error::ProviderError::http_status(
                401,
                format!(
                    "{}: Your ChatGPT session expired before this request finished.",
                    crate::providers::CODEX_RESPONSES_URL
                ),
            )
            .into());
        }
        on_chunk(
            "data: {\"type\":\"response.output_text.delta\",\"delta\":\"ok\"}\n\ndata: {\"type\":\"response.completed\"}\n\n",
        )
    }
}

#[test]
fn codex_diagnostics_detect_rewritten_prefix_and_auth_owner_change_clears_routing() {
    let script = HeaderScript {
        requests: Default::default(),
        steps: Arc::new(Mutex::new(std::collections::VecDeque::from([
            (Some("first route".into()), false),
            (None, false),
            (None, false),
            (None, true),
            (Some("new-owner-route".into()), false),
        ]))),
    };
    let provider = OpenAiCodexProvider::new(
        "fixture",
        "old-credential",
        Some("owner-one".into()),
        script.clone(),
    )
    .with_auth_refresh(|_| {
        Ok(crate::providers::CodexRefreshedAuth {
            access_token: "new-credential".into(),
            account_id: Some("owner-two".into()),
        })
    });
    let context = crate::providers::CodexTurnContext::default();
    let make_request = |prompt: &str| {
        let mut request = ProviderRequest::new(
            "fixture",
            vec![
                ChatMessage::system("private instructions"),
                ChatMessage::user(prompt),
            ],
        )
        .with_conversation_id("stable-session")
        .with_prompt_cache_key("stable-cache");
        request.codex_turn_context = Some(context.clone());
        request
    };
    let mut identities = Vec::new();
    for prompt in ["original", "original", "rewritten", "rewritten"] {
        provider
            .stream_cancellable(
                make_request(prompt),
                &AgentCancellation::default(),
                &mut |event| {
                    if let ProviderEvent::ResponseIdentity(identity) = event {
                        identities.push(identity);
                    }
                    Ok(())
                },
            )
            .unwrap();
    }
    let cache = |index: usize| identities[index].cache.as_ref().unwrap();
    assert_eq!(cache(1).previous_prefix_unchanged, Some(true));
    assert_eq!(cache(2).previous_prefix_unchanged, Some(false));
    assert_eq!(
        cache(1).configuration_fingerprint,
        cache(2).configuration_fingerprint
    );
    assert_ne!(cache(1).input_fingerprint, cache(2).input_fingerprint);
    assert_eq!(cache(4).previous_prefix_unchanged, None);
    let requests = script.requests.lock().unwrap();
    assert_eq!(requests[3].headers["x-codex-turn-state"], "first route");
    assert!(!requests[4].headers.contains_key("x-codex-turn-state"));
    assert_eq!(requests[4].headers["chatgpt-account-id"], "owner-two");
    assert!(!format!("{:?}", requests[3]).contains("first route"));
}

#[test]
fn codex_continuation_ignores_invalid_or_oversized_routing_headers() {
    for invalid in [
        "line\r\nbreak".to_string(),
        " ".to_string(),
        "x".repeat(4097),
    ] {
        let script = HeaderScript {
            requests: Default::default(),
            steps: Arc::new(Mutex::new(std::collections::VecDeque::from([
                (Some(invalid), false),
                (None, false),
            ]))),
        };
        let provider = OpenAiCodexProvider::new(
            "fixture",
            "credential",
            Some("account".into()),
            script.clone(),
        );
        let mut request = ProviderRequest::new("fixture", vec![ChatMessage::user("hello")])
            .with_conversation_id("session");
        request.codex_turn_context = Some(crate::providers::CodexTurnContext::default());
        for _ in 0..2 {
            provider
                .stream_cancellable(request.clone(), &AgentCancellation::default(), &mut |_| {
                    Ok(())
                })
                .unwrap();
        }
        assert!(
            script
                .requests
                .lock()
                .unwrap()
                .iter()
                .all(|request| !request.headers.contains_key("x-codex-turn-state"))
        );
    }
}
