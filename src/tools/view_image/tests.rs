mod preview;
use super::*;
use crate::{
    cancellation::{AgentCancellation, AgentCancellationHandle},
    config::{CustomProviderConfig, ToolSettings, ViewImageToolSettings},
    tools::ToolRuntime,
};
use base64::Engine;
use std::{
    cell::RefCell,
    collections::BTreeMap,
    fs,
    io::{Read, Write},
    net::TcpListener,
    path::PathBuf,
    sync::{Arc, Mutex, mpsc},
    time::{Duration, Instant},
};

const PNG_BYTES: &[u8] = &[0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A];

#[derive(Default)]
struct FakeVisionHttpClient {
    requests: RefCell<Vec<VisionHttpRequest>>,
    response: RefCell<String>,
}

impl FakeVisionHttpClient {
    fn with_response(response: Value) -> Self {
        Self::with_text(response.to_string())
    }

    fn with_text(response: impl Into<String>) -> Self {
        Self {
            requests: RefCell::new(Vec::new()),
            response: RefCell::new(response.into()),
        }
    }

    fn request_count(&self) -> usize {
        self.requests.borrow().len()
    }
}

impl VisionHttpClient for FakeVisionHttpClient {
    fn post_json(
        &self,
        request: VisionHttpRequest,
        _cancellation: &AgentCancellation,
    ) -> anyhow::Result<String> {
        self.requests.borrow_mut().push(request);
        Ok(self.response.borrow().clone())
    }
}

fn request_body_json(request: &VisionHttpRequest) -> Value {
    serde_json::from_str(&request.body).unwrap()
}

fn runtime(temp: &tempfile::TempDir, provider: &str, max_image_bytes: u64) -> ToolRuntime {
    let mut runtime = ToolRuntime::new_with_settings(
        temp.path(),
        ToolSettings {
            view_image: ViewImageToolSettings {
                vision_model: Some(ViewImageVisionModelSettings {
                    provider: provider.to_string(),
                    model: "vision-model".to_string(),
                }),
                absolute_paths: true,
                max_image_bytes,
            },
            ..ToolSettings::default()
        },
    )
    .unwrap();
    runtime.view_image_custom_providers = BTreeMap::from([
        (
            "local-vision".to_string(),
            CustomProviderConfig {
                label: "Local Vision".to_string(),
                base_url: "http://localhost:11434/v1".to_string(),
                fast_mode: None,
                api_key_env_var: None,
                models_dev_provider: None,
                use_responses_endpoint: false,
                supports_text_verbosity: false,
                reasoning_protocol: crate::config::CustomReasoningProtocol::default(),
                extra_models: Vec::new(),
                request_headers: Default::default(),
            },
        ),
        (
            "local-responses".to_string(),
            CustomProviderConfig {
                label: "Local Responses".to_string(),
                base_url: "http://localhost:11434/v1".to_string(),
                fast_mode: None,
                api_key_env_var: None,
                models_dev_provider: None,
                use_responses_endpoint: true,
                supports_text_verbosity: false,
                reasoning_protocol: crate::config::CustomReasoningProtocol::default(),
                extra_models: Vec::new(),
                request_headers: Default::default(),
            },
        ),
    ]);
    runtime
}

fn write_image(temp: &tempfile::TempDir, name: &str, bytes: &[u8]) -> PathBuf {
    let path = temp.path().join(name);
    fs::write(&path, bytes).unwrap();
    path
}

fn view_args(path: &Path) -> ViewImageArgs {
    ViewImageArgs {
        path: path.display().to_string(),
        prompt: "describe image".to_string(),
    }
}

fn openai_response(text: &str) -> Value {
    json!({"choices":[{"message":{"content":text}}]})
}

fn responses_response(text: &str) -> Value {
    json!({"output":[{"type":"message","content":[{"type":"output_text","text":text}]}]})
}

fn codex_sse_response(text: &str) -> String {
    format!(
        "data: {{\"type\":\"response.output_text.delta\",\"delta\":{}}}\n\ndata: {{\"type\":\"response.completed\",\"response\":{{}}}}\n\n",
        serde_json::to_string(text).unwrap()
    )
}

fn fake_jwt(account_id: &str) -> String {
    let header = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(r#"{"alg":"none"}"#);
    let payload = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(format!(
        r#"{{"https://api.openai.com/auth.chatgpt_account_id":"{account_id}"}}"#
    ));
    format!("{header}.{payload}.")
}

fn media_type_for_path(path: &Path) -> anyhow::Result<&'static str> {
    image_format_for_path(path).map(|format| format.media_type())
}

#[test]
fn media_type_maps_supported_extensions_case_insensitive() {
    assert_eq!(
        media_type_for_path(Path::new("a.PNG")).unwrap(),
        "image/png"
    );
    assert_eq!(
        media_type_for_path(Path::new("a.jpg")).unwrap(),
        "image/jpeg"
    );
    assert_eq!(
        media_type_for_path(Path::new("a.jpeg")).unwrap(),
        "image/jpeg"
    );
    assert_eq!(
        media_type_for_path(Path::new("a.gif")).unwrap(),
        "image/gif"
    );
    assert_eq!(
        media_type_for_path(Path::new("a.webp")).unwrap(),
        "image/webp"
    );
    assert!(media_type_for_path(Path::new("a.txt")).is_err());
}

#[test]
fn read_bounded_image_bytes_rejects_oversized_file() {
    let temp = tempfile::TempDir::new().unwrap();
    let path = temp.path().join("big.png");
    let mut content = PNG_BYTES.to_vec();
    content.extend(std::iter::repeat_n(0u8, 100));
    std::fs::write(&path, &content).unwrap();
    let result = read_bounded_image_bytes(&path, 10);
    assert!(result.is_err());
    assert!(result.unwrap_err().to_string().contains("exceeding"));
}

#[test]
fn magic_bytes_reject_non_image_with_image_extension() {
    let temp = tempfile::TempDir::new().unwrap();
    let path = temp.path().join("fake.png");
    std::fs::write(&path, b"this is not a PNG file").unwrap();
    let format = image_format_for_path(&path).unwrap();
    let bytes = read_bounded_image_bytes(&path, 1024 * 1024).unwrap();
    let result = validate_image_magic_bytes_for_path(&path, &bytes, format);
    assert!(result.is_err());
    assert!(result.unwrap_err().to_string().contains("does not match"));
}

#[test]
fn read_bounded_body_cancellable_returns_prompt_canceled_without_waiting_for_blocked_reader() {
    struct BlockingRead(mpsc::Receiver<()>);

    impl Read for BlockingRead {
        fn read(&mut self, _buffer: &mut [u8]) -> std::io::Result<usize> {
            let _ = self.0.recv();
            Ok(0)
        }
    }

    let (block_sender, block_receiver) = mpsc::channel();
    let (cancellation, handle): (AgentCancellation, AgentCancellationHandle) =
        AgentCancellation::default().child_token();
    handle.cancel();
    let start = Instant::now();

    let result = read_bounded_body_cancellable(
        BlockingRead(block_receiver),
        1024,
        Duration::from_secs(30),
        &cancellation,
    );

    drop(block_sender);
    assert!(result.is_err());
    assert_eq!(result.unwrap_err().to_string(), "prompt canceled");
    assert!(start.elapsed() < Duration::from_secs(2));
}

#[test]
fn parsers_reject_empty_and_extract_text() {
    assert_eq!(
        parse_openai_compatible_response(&json!({"choices":[{"message":{"content":" ok "}}]}))
            .unwrap(),
        "ok"
    );
    assert!(parse_openai_compatible_response(&json!({"choices":[]})).is_err());
    assert_eq!(
        parse_responses_response(&json!({"output":[
            {"type":"message","content":[{"type":"output_text","text":" hello"}]},
            {"type":"message","content":[{"type":"output_text","text":" world "}]}
        ]}))
        .unwrap(),
        "hello world"
    );
    assert!(parse_responses_response(&json!({"output":[]})).is_err());
    assert_eq!(
        parse_codex_sse_response(concat!(
            "data: {\"type\":\"response.output_text.delta\",\"delta\":\"hello\"}\n\n",
            "data: {\"type\":\"response.output_text.delta\",\"delta\":\" world\"}\n\n",
            "data: {\"type\":\"response.completed\",\"response\":{}}\n\n"
        ))
        .unwrap(),
        "hello world"
    );
    assert!(parse_codex_sse_response("data: {bad}\n\n").is_err());
    assert!(
        parse_codex_sse_response(
            "data: {\"type\":\"response.output_text.delta\",\"delta\":\"partial\"}\n\n"
        )
        .unwrap_err()
        .to_string()
        .contains("missing provider stream completion")
    );
    assert!(
        parse_codex_sse_response("data: {\"type\":\"response.completed\"}\n\n")
            .unwrap_err()
            .to_string()
            .contains("no output text")
    );
    assert_eq!(
        parse_anthropic_response(&json!({"content":[{"type":"text","text":"hello"},{"type":"image","x":1},{"type":"text","text":" world"}]})).unwrap(),
        "hello world"
    );
    assert!(parse_anthropic_response(&json!({"content":[{"type":"text","text":" "}]})).is_err());
}

#[test]
fn truncation_backs_off_to_utf8_boundary_and_fits_marker_within_cap() {
    const MARKER: &str = "\n\n[view_image response truncated at 65536 bytes]";
    let cap = VIEW_IMAGE_RESPONSE_MAX_BYTES - MARKER.len();
    // The 3-byte snowman starts one byte before the cut, so the cut must move back.
    let text = format!("{}☃{}", "a".repeat(cap - 1), "b".repeat(1000));
    let (truncated, was_truncated) = truncate_utf8_response(&text);
    assert!(was_truncated);
    assert!(truncated.len() <= VIEW_IMAGE_RESPONSE_MAX_BYTES);
    assert_eq!(truncated, format!("{}{MARKER}", "a".repeat(cap - 1)));
}

#[test]
fn truncated_output_respects_max_bytes_including_marker() {
    let long = "x".repeat(VIEW_IMAGE_RESPONSE_MAX_BYTES + 1000);
    let (result, truncated) = truncate_utf8_response(&long);
    assert!(truncated);
    assert!(result.len() <= VIEW_IMAGE_RESPONSE_MAX_BYTES);
}

#[test]
fn validation_and_config_errors_happen_before_http() {
    let temp = tempfile::TempDir::new().unwrap();
    let fake = FakeVisionHttpClient::with_response(openai_response("ok"));
    let image = write_image(&temp, "image.png", b"image-bytes");

    let missing_config = ToolRuntime::new(temp.path()).unwrap();
    assert!(
        missing_config
            .view_image_with_http(view_args(&image), &AgentCancellation::default(), &fake)
            .unwrap_err()
            .to_string()
            .contains("vision_model")
    );

    let rt = runtime(&temp, "local-vision", 8);
    assert!(
        rt.view_image_with_http(
            ViewImageArgs {
                path: "relative.png".to_string(),
                prompt: "p".to_string(),
            },
            &AgentCancellation::default(),
            &fake,
        )
        .unwrap_err()
        .to_string()
        .contains("No such file")
    );
    let mut disabled = runtime(&temp, "local-vision", 8);
    disabled.view_image_absolute_paths = false;
    let inside_image = write_image(&temp, "inside.png", PNG_BYTES);
    let inside_fake = FakeVisionHttpClient::with_response(openai_response("ok"));
    let inside = disabled
        .view_image_with_http(
            view_args(&inside_image),
            &AgentCancellation::default(),
            &inside_fake,
        )
        .unwrap();
    assert!(inside.success);
    assert_eq!(inside_fake.request_count(), 1);

    let outside = tempfile::TempDir::new().unwrap();
    let outside_image = write_image(&outside, "outside.png", PNG_BYTES);
    let error = disabled
        .view_image_with_http(
            view_args(&outside_image),
            &AgentCancellation::default(),
            &fake,
        )
        .unwrap_err()
        .to_string();
    assert!(error.contains("tools.view_image.absolute_paths"), "{error}");
    let image_dir = temp.path().join("dir.png");
    fs::create_dir(&image_dir).unwrap();
    assert!(
        rt.view_image_with_http(view_args(&image_dir), &AgentCancellation::default(), &fake)
            .unwrap_err()
            .to_string()
            .contains("regular file")
    );
    assert!(
        rt.view_image_with_http(
            view_args(&temp.path().join("missing.png")),
            &AgentCancellation::default(),
            &fake,
        )
        .unwrap_err()
        .to_string()
        .contains("No such file")
    );
    let txt = write_image(&temp, "bad.txt", b"x");
    assert!(
        rt.view_image_with_http(view_args(&txt), &AgentCancellation::default(), &fake)
            .unwrap_err()
            .to_string()
            .contains("unsupported image type")
    );
    assert!(
        rt.view_image_with_http(view_args(&image), &AgentCancellation::default(), &fake)
            .unwrap_err()
            .to_string()
            .contains("exceeding")
    );
    assert_eq!(fake.request_count(), 0);
}

#[test]
fn fake_http_openai_request_contains_required_body_and_result_excludes_request() {
    let temp = tempfile::TempDir::new().unwrap();
    let image = write_image(&temp, "image.png", PNG_BYTES);
    let runtime = runtime(&temp, "local-vision", 1024);
    let fake = FakeVisionHttpClient::with_response(openai_response("visible answer"));

    let result = runtime
        .view_image_with_http(view_args(&image), &AgentCancellation::default(), &fake)
        .unwrap();
    let requests = fake.requests.borrow();
    let body = request_body_json(&requests[0]);
    let body_text = &requests[0].body;

    assert_eq!(body["messages"][0]["content"], SYSTEM_PROMPT.trim());
    assert!(body_text.contains("describe image"));
    assert!(body_text.contains("data:image/png;base64,iVBORw0KGgo="));
    assert_eq!(body["stream"], false);
    assert_eq!(body["model"], "vision-model");
    let surfaces = format!(
        "{}{}{}",
        result.content,
        result.metadata,
        serde_json::to_string(&result).unwrap()
    );
    assert!(!surfaces.contains("data:image"), "{surfaces}");
    assert!(!surfaces.contains("iVBORw0KGgo="), "{surfaces}");
    assert!(!surfaces.contains("messages"), "{surfaces}");
}

#[test]
fn custom_provider_with_use_responses_endpoint_hits_responses_url() {
    let temp = tempfile::TempDir::new().unwrap();
    let image = write_image(&temp, "image.png", PNG_BYTES);
    let runtime = runtime(&temp, "local-responses", 1024);
    let fake = FakeVisionHttpClient::with_response(responses_response("responses ok"));

    let result = runtime
        .view_image_with_http(view_args(&image), &AgentCancellation::default(), &fake)
        .unwrap();
    let requests = fake.requests.borrow();

    assert_eq!(result.content, "responses ok");
    assert_eq!(requests[0].url, "http://localhost:11434/v1/responses");
    let body = request_body_json(&requests[0]);
    assert_eq!(body["input"][0]["content"][1]["type"], "input_image");
}

#[test]
fn anthropic_request_body_contains_required_fields() {
    let config = VisionConfig {
        provider: "anthropic".to_string(),
        model: "claude-vision".to_string(),
        provider_kind: VisionProvider::Anthropic {
            api_key: "secret-key".to_string(),
        },
        text_verbosity: None,
    };
    let request = build_vision_request(
        &config,
        "system prompt",
        "user prompt",
        "image/jpeg",
        "QUJD".to_string(),
    );
    let body = request_body_json(&request);
    let body_text = &request.body;

    assert!(body_text.contains("system prompt"));
    assert!(body_text.contains("user prompt"));
    assert!(body_text.contains("image/jpeg"));
    assert!(body_text.contains("QUJD"));
    assert_eq!(body["stream"], false);
    assert_eq!(body["max_tokens"], 4096);
    assert_eq!(body["model"], "claude-vision");
}

#[test]
fn responses_request_body_contains_required_fields() {
    let config = VisionConfig {
        provider: "openai".to_string(),
        model: "gpt-vision".to_string(),
        provider_kind: VisionProvider::OpenAiResponses {
            responses_url: OPENAI_RESPONSES_URL.to_string(),
            api_key: "secret-key".to_string(),
        },
        text_verbosity: None,
    };
    let request = build_vision_request(
        &config,
        "system prompt",
        "user prompt",
        "image/png",
        "QUJD".to_string(),
    );
    let body = request_body_json(&request);

    assert_eq!(request.url, OPENAI_RESPONSES_URL);
    assert_eq!(request.headers["authorization"], "Bearer secret-key");
    assert_eq!(body["instructions"], "system prompt");
    assert_eq!(body["stream"], false);
    assert_eq!(body["model"], "gpt-vision");
    assert_eq!(body["input"][0]["role"], "user");
    assert_eq!(body["input"][0]["content"][0]["type"], "input_text");
    assert_eq!(body["input"][0]["content"][0]["text"], "user prompt");
    assert_eq!(body["input"][0]["content"][1]["type"], "input_image");
    assert_eq!(
        body["input"][0]["content"][1]["image_url"],
        "data:image/png;base64,QUJD"
    );
}

#[test]
fn codex_view_image_normalizes_alias_for_header_and_body() {
    let config = VisionConfig {
        provider: OPENAI_CODEX_PROVIDER.to_string(),
        model: "gpt-5.6".to_string(),
        provider_kind: VisionProvider::OpenAiCodex {
            access_token: "token".to_string(),
            account_id: "account".to_string(),
        },
        text_verbosity: None,
    };
    let request = build_vision_request(
        &config,
        "system prompt",
        "user prompt",
        "image/png",
        "QUJD".to_string(),
    );
    let body = request_body_json(&request);

    assert_eq!(request.headers["x-codex-routing-hint"], "model=gpt-5.6-sol");
    assert_eq!(body["model"], "gpt-5.6-sol");
}

#[test]
fn responses_request_body_serializes_each_optional_text_verbosity() {
    for (verbosity, expected) in [
        (crate::config::TextVerbosity::Low, "low"),
        (crate::config::TextVerbosity::Medium, "medium"),
        (crate::config::TextVerbosity::High, "high"),
    ] {
        let body = responses_view_image_body(
            "gpt-vision",
            "system",
            "prompt",
            "image/png",
            "QUJD".to_string(),
            Some(verbosity),
        );
        let body = serde_json::from_str::<Value>(&body).unwrap();
        assert_eq!(body["text"]["verbosity"], expected);
    }

    let body = responses_view_image_body(
        "gpt-vision",
        "system",
        "prompt",
        "image/png",
        "QUJD".to_string(),
        None,
    );
    let body = serde_json::from_str::<Value>(&body).unwrap();
    assert!(body.get("text").is_none());
}

#[test]
fn unsupported_providers_reject_without_consuming_global_api_keys_or_selected_model() {
    let env = crate::test_support::env::env_lock();
    env.set_var("MC_API_KEY", "mc-secret");
    env.set_var("OPENAI_API_KEY", "openai-secret");
    let temp = tempfile::TempDir::new().unwrap();
    let fake = FakeVisionHttpClient::with_response(responses_response("ok"));
    let image = write_image(&temp, "image.png", PNG_BYTES);

    let provider = "unknown";
    let error = runtime(&temp, provider, 1024)
        .view_image_with_http(view_args(&image), &AgentCancellation::default(), &fake)
        .unwrap_err()
        .to_string();
    assert!(error.contains(provider), "{error}");
    assert!(!error.contains("mc-secret"), "{error}");
    assert!(!error.contains("openai-secret"), "{error}");
    assert_eq!(fake.request_count(), 0);

    let result = runtime(&temp, "openai", 1024)
        .view_image_with_http(view_args(&image), &AgentCancellation::default(), &fake)
        .unwrap();
    assert_eq!(result.content, "ok");
    let requests = fake.requests.borrow();
    assert_eq!(requests[0].url, OPENAI_RESPONSES_URL);
    let body = request_body_json(&requests[0]);
    assert_eq!(body["input"][0]["content"][1]["type"], "input_image");
    assert!(requests[0].headers["authorization"].contains("openai-secret"));
    env.remove_var("MC_API_KEY");
    env.remove_var("OPENAI_API_KEY");
}

#[test]
fn openai_codex_view_image_refreshes_expired_oauth_before_use() {
    let temp = tempfile::TempDir::new().unwrap();
    let paths = crate::config::McPaths::from_root(temp.path().join("mc"));
    crate::config::write_auth(
        &paths,
        &crate::config::Auth {
            providers: BTreeMap::from([(
                OPENAI_CODEX_PROVIDER.to_string(),
                crate::config::AuthProviderRecord::OAuth {
                    access: "codex-old".to_string(),
                    refresh: Some("codex-refresh".to_string()),
                    expires: Some(1),
                    account_id: Some("acct_old".to_string()),
                },
            )]),
            ..crate::config::Auth::default()
        },
    )
    .unwrap();
    let calls = Arc::new(Mutex::new(0));
    let calls_for_exchange = Arc::clone(&calls);

    let credential = resolve_openai_codex_view_image_credential_with_exchange(&paths, |refresh| {
        *calls_for_exchange.lock().unwrap() += 1;
        assert_eq!(refresh, "codex-refresh");
        Ok(crate::config::NormalizedToken {
            access: "codex-new".to_string(),
            refresh: None,
            expires: Some(4102444800),
            account_id: "acct_new".to_string(),
        })
    })
    .unwrap();

    assert_eq!(*calls.lock().unwrap(), 1);
    assert_eq!(
        credential,
        ProviderCredential::OAuth {
            access: "codex-new".to_string(),
            account_id: Some("acct_new".to_string())
        }
    );
}

#[test]
fn openai_codex_view_image_fresh_oauth_skips_refresh() {
    let temp = tempfile::TempDir::new().unwrap();
    let paths = crate::config::McPaths::from_root(temp.path().join("mc"));
    crate::config::write_auth(
        &paths,
        &crate::config::Auth {
            providers: BTreeMap::from([(
                OPENAI_CODEX_PROVIDER.to_string(),
                crate::config::AuthProviderRecord::OAuth {
                    access: "codex-fresh".to_string(),
                    refresh: Some("codex-refresh".to_string()),
                    expires: Some(4102444800),
                    account_id: Some("acct_123".to_string()),
                },
            )]),
            ..crate::config::Auth::default()
        },
    )
    .unwrap();
    let calls = Arc::new(Mutex::new(0));
    let calls_for_exchange = Arc::clone(&calls);

    let credential = resolve_openai_codex_view_image_credential_with_exchange(&paths, |_| {
        *calls_for_exchange.lock().unwrap() += 1;
        unreachable!("fresh codex token must not refresh")
    })
    .unwrap();

    assert_eq!(*calls.lock().unwrap(), 0);
    assert_eq!(
        credential,
        ProviderCredential::OAuth {
            access: "codex-fresh".to_string(),
            account_id: Some("acct_123".to_string())
        }
    );
}

#[test]
fn openai_codex_view_image_expired_without_refresh_reports_relogin() {
    let temp = tempfile::TempDir::new().unwrap();
    let paths = crate::config::McPaths::from_root(temp.path().join("mc"));
    crate::config::write_auth(
        &paths,
        &crate::config::Auth {
            providers: BTreeMap::from([(
                OPENAI_CODEX_PROVIDER.to_string(),
                crate::config::AuthProviderRecord::OAuth {
                    access: "codex-expired".to_string(),
                    refresh: None,
                    expires: Some(1),
                    account_id: Some("acct_123".to_string()),
                },
            )]),
            ..crate::config::Auth::default()
        },
    )
    .unwrap();

    let error = resolve_openai_codex_view_image_credential_with_exchange(&paths, |_| {
        unreachable!("missing refresh token must reject before exchange")
    })
    .unwrap_err()
    .to_string();

    assert!(
        error.contains("view_image provider 'openai-codex' OAuth refresh failed"),
        "{error}"
    );
    assert!(error.contains(OPENAI_CODEX_RELOGIN_GUIDANCE), "{error}");
}

#[test]
fn openai_codex_uses_codex_backend_with_provider_keyed_oauth() {
    let env = crate::test_support::env::env_lock();
    env.remove_var("MC_API_KEY");
    env.remove_var("OPENAI_API_KEY");
    let temp = tempfile::TempDir::new().unwrap();
    let paths = crate::config::McPaths::from_root(temp.path().join("mc"));
    crate::config::write_auth(
        &paths,
        &crate::config::Auth {
            providers: BTreeMap::from([(
                OPENAI_CODEX_PROVIDER.to_string(),
                crate::config::AuthProviderRecord::OAuth {
                    access: "codex-access".to_string(),
                    refresh: Some("codex-refresh".to_string()),
                    expires: Some(4102444800),
                    account_id: Some("acct_123".to_string()),
                },
            )]),
            ..crate::config::Auth::default()
        },
    )
    .unwrap();
    let image = write_image(&temp, "image.png", PNG_BYTES);
    let mut runtime = runtime(&temp, OPENAI_CODEX_PROVIDER, 1024);
    runtime.view_image_paths = Some(paths);
    let fake = FakeVisionHttpClient::with_text(codex_sse_response("codex ok"));

    let result = runtime
        .view_image_with_http(view_args(&image), &AgentCancellation::default(), &fake)
        .unwrap();
    let requests = fake.requests.borrow();
    let request = &requests[0];
    let body = request_body_json(request);

    assert_eq!(result.content, "codex ok");
    assert_eq!(request.url, CODEX_RESPONSES_URL);
    assert_ne!(request.url, OPENAI_RESPONSES_URL);
    assert_eq!(request.headers["authorization"], "Bearer codex-access");
    assert_eq!(request.headers["chatgpt-account-id"], "acct_123");
    assert_eq!(request.headers["originator"], "codex_cli_rs");
    assert_eq!(request.headers["user-agent"], "codex_cli_rs/0.159.0");
    assert_eq!(request.headers["openai-beta"], "responses=experimental");
    assert_eq!(request.headers["accept"], "text/event-stream");
    assert_eq!(request.headers["content-type"], "application/json");
    assert_eq!(
        request.headers["x-codex-routing-hint"],
        "model=vision-model"
    );
    assert_eq!(body["model"], "vision-model");
    assert_eq!(body["store"], false);
    assert_eq!(body["stream"], true);
    assert_eq!(body["instructions"], SYSTEM_PROMPT.trim());
    assert_eq!(body["text"]["verbosity"], "low");
    assert_eq!(body["include"][0], "reasoning.encrypted_content");
    assert_eq!(body["input"][0]["role"], "user");
    assert_eq!(body["input"][0]["content"][0]["type"], "input_text");
    assert_eq!(body["input"][0]["content"][0]["text"], "describe image");
    assert_eq!(body["input"][0]["content"][1]["type"], "input_image");
    assert_eq!(
        body["input"][0]["content"][1]["image_url"],
        "data:image/png;base64,iVBORw0KGgo="
    );
    assert!(body.get("tools").is_none());
    assert!(body.get("tool_choice").is_none());
    assert!(body.get("parallel_tool_calls").is_none());
}

#[test]
fn openai_codex_resolves_account_id_from_jwt_and_rejects_missing_account_before_http() {
    let env = crate::test_support::env::env_lock();
    env.remove_var("MC_API_KEY");
    env.remove_var("OPENAI_API_KEY");
    let temp = tempfile::TempDir::new().unwrap();
    let paths = crate::config::McPaths::from_root(temp.path().join("mc"));
    crate::config::write_auth(
        &paths,
        &crate::config::Auth {
            providers: BTreeMap::from([(
                OPENAI_CODEX_PROVIDER.to_string(),
                crate::config::AuthProviderRecord::OAuth {
                    access: fake_jwt("acct_jwt"),
                    refresh: Some("codex-refresh".to_string()),
                    expires: Some(4102444800),
                    account_id: None,
                },
            )]),
            ..crate::config::Auth::default()
        },
    )
    .unwrap();
    let image = write_image(&temp, "image.png", PNG_BYTES);
    let mut runtime = runtime(&temp, OPENAI_CODEX_PROVIDER, 1024);
    runtime.view_image_paths = Some(paths.clone());
    let fake = FakeVisionHttpClient::with_text(codex_sse_response("jwt ok"));

    runtime
        .view_image_with_http(view_args(&image), &AgentCancellation::default(), &fake)
        .unwrap();
    assert_eq!(
        fake.requests.borrow()[0].headers["chatgpt-account-id"],
        "acct_jwt"
    );

    crate::config::write_auth(
        &paths,
        &crate::config::Auth {
            providers: BTreeMap::from([(
                OPENAI_CODEX_PROVIDER.to_string(),
                crate::config::AuthProviderRecord::OAuth {
                    access: "not-a-jwt".to_string(),
                    refresh: Some("codex-refresh".to_string()),
                    expires: Some(4102444800),
                    account_id: None,
                },
            )]),
            ..crate::config::Auth::default()
        },
    )
    .unwrap();
    let fake = FakeVisionHttpClient::with_text(codex_sse_response("unused"));
    let error = runtime
        .view_image_with_http(view_args(&image), &AgentCancellation::default(), &fake)
        .unwrap_err()
        .to_string();
    assert!(error.contains("missing ChatGPT account id"), "{error}");
    assert_eq!(fake.request_count(), 0);
}

#[test]
fn successful_provider_echoed_data_url_is_redacted_from_all_result_surfaces() {
    let temp = tempfile::TempDir::new().unwrap();
    let image = write_image(&temp, "image.png", PNG_BYTES);
    let runtime = runtime(&temp, "local-vision", 1024);
    let echoed = "provider echoed data:image/png;base64,YWJj in success response";
    let fake = FakeVisionHttpClient::with_response(openai_response(echoed));

    let result = runtime
        .view_image_with_http(view_args(&image), &AgentCancellation::default(), &fake)
        .unwrap();
    let call = crate::providers::ToolCall {
        id: "call_view_image".to_string(),
        name: tool_name::VIEW_IMAGE.to_string(),
        arguments: json!({"path": image.display().to_string(), "prompt": "describe image"}),
    };
    let display_summary = crate::output::tool_display_summary(&call, &result);
    let hook_like_payload = json!({"tool":"view_image","result":result});
    let surfaces = format!(
        "{}{}{}{:?}{}",
        hook_like_payload["result"]["content"],
        hook_like_payload["result"]["metadata"],
        serde_json::to_string(&hook_like_payload["result"]).unwrap(),
        display_summary,
        hook_like_payload
    );

    assert!(
        surfaces.contains("data:<redacted>;base64,<redacted>"),
        "{surfaces}"
    );
    assert!(!surfaces.contains("data:image"), "{surfaces}");
    assert!(!surfaces.contains("YWJj"), "{surfaces}");
    assert!(!surfaces.contains("messages"), "{surfaces}");
}

#[test]
fn provider_error_echoing_base64_is_bounded_and_redacted() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!(
        "http://{}/v1/chat/completions",
        listener.local_addr().unwrap()
    );
    let echoed = format!("data:image/png;base64,{}", "A".repeat(6000));
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut buffer = [0_u8; 8192];
        let _ = stream.read(&mut buffer).unwrap();
        let response = format!(
            "HTTP/1.1 500 Internal Server Error\r\ncontent-length: {}\r\n\r\n{}",
            echoed.len(),
            echoed
        );
        stream.write_all(response.as_bytes()).unwrap();
    });
    let error = post_json(
        VisionHttpRequest {
            url,
            headers: json_headers(),
            body: json!({"x":"y"}).to_string(),
        },
        &AgentCancellation::default(),
    )
    .unwrap_err()
    .to_string();
    server.join().unwrap();

    assert!(!error.contains("data:image/png;base64"), "{error}");
    assert!(!error.contains(&"A".repeat(256)), "{error}");
    assert!(error.len() < 4600, "{}", error.len());
}

#[test]
fn post_json_observes_cancellation_during_header_wait() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!(
        "http://{}/v1/chat/completions",
        listener.local_addr().unwrap()
    );
    let (accepted_tx, accepted_rx) = mpsc::channel();
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        accepted_tx.send(()).unwrap();
        let mut buffer = [0_u8; 8192];
        let _ = stream.read(&mut buffer);
    });
    let (cancellation, handle): (AgentCancellation, AgentCancellationHandle) =
        AgentCancellation::default().child_token();
    let canceler = std::thread::spawn(move || {
        accepted_rx.recv().unwrap();
        std::thread::sleep(Duration::from_millis(50));
        handle.cancel();
    });
    let started = Instant::now();
    let _error = post_json(
        VisionHttpRequest {
            url,
            headers: json_headers(),
            body: json!({"x":"y"}).to_string(),
        },
        &cancellation,
    )
    .unwrap_err();
    canceler.join().unwrap();
    server.join().unwrap();

    assert!(started.elapsed() < Duration::from_secs(1));
}

#[test]
fn response_cap_sets_truncated_metadata() {
    let temp = tempfile::TempDir::new().unwrap();
    let image = write_image(&temp, "image.png", PNG_BYTES);
    let runtime = runtime(&temp, "local-vision", 1024);
    let fake = FakeVisionHttpClient::with_response(openai_response(&"a".repeat(70 * 1024)));

    let result = runtime
        .view_image_with_http(view_args(&image), &AgentCancellation::default(), &fake)
        .unwrap();

    assert_eq!(result.metadata[meta::TRUNCATED], true);
    assert!(result.content.len() <= VIEW_IMAGE_RESPONSE_MAX_BYTES);
    assert!(
        result
            .content
            .contains("[view_image response truncated at 65536 bytes]")
    );
}
