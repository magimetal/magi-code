use super::*;
use crate::cancellation::is_run_canceled;
use crate::providers::{
    OpenAiCodexProvider, provider_from_selection_with_settings,
    provider_from_selection_with_settings_with_codex_exchange,
};
use crate::{
    auth::ProviderCredential, config::McPaths, context::ContextBudgetOverride,
    instructions::InstructionFile, model_catalog::ModelCatalogEntry, skills::SkillDiscovery,
};
use std::{collections::BTreeMap, path::PathBuf};
#[derive(Debug, Clone)]
struct NoopTransport;

fn profile() -> PrimaryAgentProfile {
    PrimaryAgentProfile {
        id: "tars".to_string(),
        name: "TARS".to_string(),
        description: "Tactical".to_string(),
        path: PathBuf::new(),
        prompt: "PRIMARY BODY".to_string(),
    }
}

fn base_agent() -> AgentSession {
    AgentSession::new(
        "gpt-test",
        &[] as &[InstructionFile],
        &SkillDiscovery::default(),
    )
}

fn base_config(paths: McPaths, provider: &str, model: &str) -> EffectiveConfig {
    EffectiveConfig {
        provider: Some(provider.to_string()),
        model: Some(model.to_string()),
        no_color: false,
        file_autocomplete_respects_gitignore: true,
        custom_providers: BTreeMap::new(),
        thinking_level: crate::thinking::ThinkingLevel::Default,
        auth: Some(ProviderCredential::OAuth {
            access: "test-token".to_string(),
            account_id: Some("acct".to_string()),
        }),
        paths,
    }
}

#[derive(Default)]
struct AutoCompactSink {
    events: Vec<OutputEvent>,
    cancel_on_completed: Option<Arc<std::sync::atomic::AtomicBool>>,
    cancel_on_started: Option<Arc<std::sync::atomic::AtomicBool>>,
    #[cfg(unix)]
    make_session_read_only_on_completed: Option<PathBuf>,
    #[cfg(unix)]
    make_session_read_only_on_tool_result: Option<PathBuf>,
    enqueue_steering_on_completed: Option<(AgentSteering, String)>,
    recall_reserved_on_completed: Option<AgentSteering>,
}

impl crate::agent::AgentOutputSink for AutoCompactSink {
    fn assistant_delta(&mut self, _text: &str) -> anyhow::Result<()> {
        Ok(())
    }

    fn output_event(&mut self, event: OutputEvent) -> anyhow::Result<()> {
        if matches!(event, OutputEvent::CompactionStarted)
            && let Some(cancelled) = self.cancel_on_started.as_ref()
        {
            cancelled.store(true, std::sync::atomic::Ordering::Release);
        }
        if matches!(event, OutputEvent::CompactionCompleted { .. })
            && let Some(cancelled) = self.cancel_on_completed.as_ref()
        {
            cancelled.store(true, std::sync::atomic::Ordering::Release);
        }
        if matches!(event, OutputEvent::ToolResult { .. }) {
            #[cfg(unix)]
            if let Some(path) = self.make_session_read_only_on_tool_result.as_ref() {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o400))?;
            }
        }
        if matches!(event, OutputEvent::CompactionCompleted { .. }) {
            if let Some(steering) = self.recall_reserved_on_completed.take() {
                assert_eq!(steering.pending_count(), 0);
                assert_eq!(
                    steering.restore_pending_messages(|_| {
                        panic!("projected follow-up must remain reserved until persistence")
                    }),
                    Ok(false)
                );
            }
            #[cfg(unix)]
            if let Some(path) = self.make_session_read_only_on_completed.as_ref() {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o400))?;
            }
            if let Some((steering, text)) = self.enqueue_steering_on_completed.take() {
                steering
                    .try_enqueue(text)
                    .map_err(|error| anyhow::anyhow!("enqueue test steering: {error:?}"))?;
            }
        }
        self.events.push(event);
        Ok(())
    }

    fn tool_block(&mut self, _block: &str) -> anyhow::Result<()> {
        Ok(())
    }
}

fn start_auto_compact_server(
    responses: Vec<Result<&'static str, &'static str>>,
    allow_missing_last_request: bool,
) -> (
    String,
    std::thread::JoinHandle<anyhow::Result<Vec<Vec<u8>>>>,
) {
    use std::io::{Read, Write};
    use std::net::TcpListener;

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let address = listener.local_addr().unwrap();
    let handle = std::thread::spawn(move || {
        let mut requests = Vec::with_capacity(responses.len());
        let response_count = responses.len();
        for (index, response_body) in responses.into_iter().enumerate() {
            let optional = allow_missing_last_request && index + 1 == response_count;
            let max_idle_attempts = if optional { 50 } else { 1_000 };
            let mut idle_attempts = 0;
            let (mut stream, _) = loop {
                match listener.accept() {
                    Ok(connection) => {
                        connection.0.set_nonblocking(false)?;
                        break connection;
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        idle_attempts += 1;
                        if idle_attempts >= max_idle_attempts {
                            if optional {
                                return Ok(requests);
                            }
                            anyhow::bail!("timed out waiting for test provider request");
                        }
                        std::thread::sleep(std::time::Duration::from_millis(10));
                    }
                    Err(error) => return Err(error.into()),
                }
            };
            let mut request = Vec::new();
            let mut buffer = [0_u8; 8192];
            let (header_end, content_length) = loop {
                let count = stream.read(&mut buffer)?;
                if count == 0 {
                    anyhow::bail!("test server received premature request EOF");
                }
                request.extend_from_slice(&buffer[..count]);
                if let Some(header_end) = request.windows(4).position(|part| part == b"\r\n\r\n") {
                    let headers = std::str::from_utf8(&request[..header_end])?;
                    let content_length = headers
                        .lines()
                        .find_map(|line| {
                            let (name, value) = line.split_once(':')?;
                            name.eq_ignore_ascii_case("content-length")
                                .then(|| value.trim().parse::<usize>().ok())
                                .flatten()
                        })
                        .ok_or_else(|| anyhow::anyhow!("test request missing Content-Length"))?;
                    break (header_end, content_length);
                }
            };
            while request.len() < header_end + 4 + content_length {
                let count = stream.read(&mut buffer)?;
                if count == 0 {
                    anyhow::bail!("test server received truncated request body");
                }
                request.extend_from_slice(&buffer[..count]);
            }
            requests.push(request);
            match response_body {
                Ok(text) => {
                    let payload = if text == "__read_large_tool__" {
                        concat!(
                                "data: {\"choices\":[{\"delta\":{\"content\":\"first done\"}}]}\n\n",
                                "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_large_read\",\"function\":{\"name\":\"read\",\"arguments\":\"{\\\"paths\\\":[\\\"large.txt\\\"]}\"}}]}}]}\n\n",
                                "data: {\"choices\":[{\"finish_reason\":\"tool_calls\"}]}\n\n",
                                "data: [DONE]\n\n"
                            )
                            .to_string()
                    } else if text == "__reasoning_only__" {
                        concat!(
                                "data: {\"choices\":[{\"delta\":{\"reasoning_content\":\"Need to preserve context before continuing.\"}}]}\n\n",
                                "data: {\"choices\":[{\"finish_reason\":\"stop\"}]}\n\n",
                                "data: [DONE]\n\n"
                            )
                            .to_string()
                    } else if text == "__request_compaction__" {
                        concat!(
                                "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_compact\",\"function\":{\"name\":\"magi_control\",\"arguments\":\"{\\\"action\\\":\\\"compact\\\",\\\"context\\\":\\\"Keep the next step: finish current task.\\\"}\"}}]}}]}\n\n",
                                "data: {\"choices\":[{\"finish_reason\":\"tool_calls\"}]}\n\n",
                                "data: [DONE]\n\n"
                            )
                            .to_string()
                    } else {
                        format!(
                            "data: {{\"choices\":[{{\"delta\":{{\"content\":\"{text}\"}}}}]}}\n\ndata: {{\"choices\":[{{\"finish_reason\":\"stop\"}}],\"usage\":{{\"prompt_tokens\":17,\"completion_tokens\":3,\"total_tokens\":29}}}}\n\ndata: [DONE]\n\n"
                        )
                    };
                    let response = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        payload.len(),
                        payload
                    );
                    stream.write_all(response.as_bytes())?;
                }
                Err(message) => {
                    let response = format!(
                        "HTTP/1.1 400 Bad Request\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        message.len(),
                        message
                    );
                    stream.write_all(response.as_bytes())?;
                }
            }
            stream.flush()?;
        }
        Ok(requests)
    });
    (format!("http://{address}/v1"), handle)
}

fn prepare_auto_compact_fixture(
    temp: &tempfile::TempDir,
    base_url: &str,
    threshold_tokens: u64,
) -> (EffectiveConfig, Settings, Session) {
    prepare_auto_compact_fixture_with_history(temp, base_url, threshold_tokens, 200_000)
}

fn prepare_auto_compact_fixture_with_history(
    temp: &tempfile::TempDir,
    base_url: &str,
    threshold_tokens: u64,
    history_chars: usize,
) -> (EffectiveConfig, Settings, Session) {
    let paths = McPaths::from_root(temp.path().join("mc"));
    let provider_id = format!(
        "local-auto-{}",
        base_url.trim_end_matches("/v1").rsplit(':').next().unwrap()
    );
    let mut config = base_config(paths.clone(), &provider_id, "test-model");
    config.auth = Some(ProviderCredential::NoAuth);
    let mut custom = crate::config::make_custom_provider_config("Local", base_url, "").unwrap();
    // This fixture serves Chat Completions responses.
    custom.use_responses_endpoint = false;
    config.custom_providers.insert(provider_id.clone(), custom);
    let settings = Settings {
        custom_providers: config.custom_providers.clone(),
        context: Some(crate::context::ContextBudget {
            max_tokens: 500_000,
            reserve_tokens: 0,
            ..crate::context::ContextBudget::default()
        }),
        compaction: crate::config::CompactionSettings {
            auto: crate::config::AutoCompactionSettings {
                enabled: true,
                threshold_percent: None,
                threshold_tokens: Some(threshold_tokens),
                max_compactions_per_run: None,
            },
            ..crate::config::CompactionSettings::default()
        },
        ..Settings::default()
    };
    crate::config::write_settings(&paths, &settings).unwrap();
    let mut catalog_entry = ModelCatalogEntry::new(&provider_id, "test-model");
    catalog_entry.supports_reasoning = Some(false);
    crate::model_catalog::write_catalog_cache_for_configured_provider(
        &paths,
        &provider_id,
        &[catalog_entry],
    )
    .unwrap();
    let manager = crate::sessions::SessionManager::new(paths.sessions.clone());
    let session = manager.create().unwrap();
    crate::sessions::record_session_event(
        Some(&session),
        temp.path(),
        crate::sessions::SessionEventKind::UserInput,
        serde_json::json!({"text": "x".repeat(history_chars)}),
    )
    .unwrap();
    crate::sessions::record_session_event(
        Some(&session),
        temp.path(),
        crate::sessions::SessionEventKind::AssistantOutput,
        serde_json::json!({"text": "old answer"}),
    )
    .unwrap();
    (config, settings, session)
}

fn run_auto_compact_fixture(
    temp: &tempfile::TempDir,
    config: &EffectiveConfig,
    settings: Settings,
    session: &Session,
    sink: &mut AutoCompactSink,
    steering: Option<AgentSteering>,
    cancellation: Option<Arc<std::sync::atomic::AtomicBool>>,
) -> anyhow::Result<crate::agent::AgentRunOutput> {
    run_auto_compact_fixture_in_mode(
        temp,
        config,
        settings,
        session,
        sink,
        steering,
        cancellation,
        InvocationMode::Print,
    )
}

fn run_auto_compact_fixture_with_prompt(
    temp: &tempfile::TempDir,
    config: &EffectiveConfig,
    settings: Settings,
    session: &Session,
    sink: &mut AutoCompactSink,
    prompt: &str,
    cancellation: Option<Arc<std::sync::atomic::AtomicBool>>,
) -> anyhow::Result<crate::agent::AgentRunOutput> {
    let options = ProviderRunOptions {
        subagent_controls: None,
        settings: Some(settings),
        prompt,
        session: Some(session),
        cwd: temp.path(),
        output_sink: Some(sink),
        selected_primary_agent: None,
        cancellation,
        session_title_notifier: None,
        herdr_reporter: None,

        invocation_mode: InvocationMode::Print,
        disabled_tools: None,
        disabled_subagent_profiles: None,
        subagent_profile_discovery: None,
        mcp: None,
    };
    run_provider_once_streaming_with_steering(
        config,
        &[],
        &crate::skills::SkillDiscovery::default(),
        options,
        AgentSteering::new(),
    )
}

fn run_auto_compact_fixture_with_herdr(
    temp: &tempfile::TempDir,
    config: &EffectiveConfig,
    settings: Settings,
    session: &Session,
    sink: &mut AutoCompactSink,
    reporter: crate::herdr::HerdrReporter,
) -> anyhow::Result<crate::agent::AgentRunOutput> {
    run_provider_once_streaming_with_steering(
        config,
        &[],
        &crate::skills::SkillDiscovery::default(),
        ProviderRunOptions {
            subagent_controls: None,
            settings: Some(settings),
            prompt: "finish current task",
            session: Some(session),
            cwd: temp.path(),
            output_sink: Some(sink),
            selected_primary_agent: None,
            cancellation: None,
            session_title_notifier: None,
            herdr_reporter: Some(reporter),
            invocation_mode: InvocationMode::Print,
            disabled_tools: None,
            disabled_subagent_profiles: None,
            subagent_profile_discovery: None,
            mcp: None,
        },
        AgentSteering::new(),
    )
}

fn write_large_context_fixture(temp: &tempfile::TempDir) {
    std::fs::write(
        temp.path().join("large.txt"),
        format!(
            "IN_TURN_CONTEXT_OVERFLOW_MARKER\n{}",
            "0123456789abcdef".repeat(56_250)
        ),
    )
    .unwrap();
}

fn assert_no_failed_turn_status(session: &Session) {
    let mut paths = vec![session.path().to_path_buf()];
    let history = session
        .path()
        .parent()
        .unwrap()
        .join(".history")
        .join(session.id());
    if let Ok(entries) = std::fs::read_dir(history) {
        paths.extend(entries.flatten().map(|entry| entry.path()));
    }
    for path in paths {
        let Ok(contents) = std::fs::read_to_string(&path) else {
            continue;
        };
        for line in contents.lines() {
            let event: serde_json::Value = serde_json::from_str(line).unwrap();
            assert!(
                event["event_type"] != "turn_status" || event["payload"]["status"] != "failed",
                "recoverable compaction boundary persisted failed status in {}",
                path.display()
            );
        }
    }
}

struct PromptRejectingProvider {
    inner: Arc<dyn crate::providers::Provider>,
    reject_requests: Vec<usize>,
    request_count: std::sync::atomic::AtomicUsize,
}

impl crate::providers::Provider for PromptRejectingProvider {
    fn stream_cancellable(
        &self,
        request: crate::providers::ProviderRequest,
        cancellation: &AgentCancellation,
        on_event: &mut dyn FnMut(crate::providers::ProviderEvent) -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        let index = self
            .request_count
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        if self.reject_requests.contains(&index) {
            return Err(crate::providers::error::ProviderError::prompt_too_long(
                "Claude CLI rejected prompt as too long; run /compact or start /new",
            )
            .into());
        }
        self.inner
            .stream_cancellable(request, cancellation, on_event)
    }
}

fn run_prompt_rejection_fixture(
    temp: &tempfile::TempDir,
    config: &EffectiveConfig,
    settings: Settings,
    session: &Session,
    sink: &mut AutoCompactSink,
    reject_requests: Vec<usize>,
) -> (anyhow::Result<crate::agent::AgentRunOutput>, usize) {
    let mut options = ProviderRunOptions {
        subagent_controls: None,
        settings: Some(settings),
        prompt: "finish current task",
        session: Some(session),
        cwd: temp.path(),
        output_sink: Some(sink),
        selected_primary_agent: None,
        cancellation: None,
        session_title_notifier: None,
        herdr_reporter: None,
        invocation_mode: InvocationMode::MissionControl,
        disabled_tools: None,
        disabled_subagent_profiles: None,
        subagent_profile_discovery: None,
        mcp: None,
    };
    let mut prepared = preparation::prepare(
        config,
        &[],
        &SkillDiscovery::default(),
        &mut options,
        AgentCancellation::default(),
    )
    .unwrap();
    let provider = Arc::new(PromptRejectingProvider {
        inner: prepared.provider,
        reject_requests,
        request_count: std::sync::atomic::AtomicUsize::new(0),
    });
    prepared.provider = provider.clone();
    let output = auto_compaction::run(prepared, &[], &mut options, None);
    let request_count = provider
        .request_count
        .load(std::sync::atomic::Ordering::Relaxed);
    (output, request_count)
}

#[expect(clippy::too_many_arguments)]
fn run_auto_compact_fixture_in_mode(
    temp: &tempfile::TempDir,
    config: &EffectiveConfig,
    settings: Settings,
    session: &Session,
    sink: &mut AutoCompactSink,
    steering: Option<AgentSteering>,
    cancellation: Option<Arc<std::sync::atomic::AtomicBool>>,
    invocation_mode: InvocationMode,
) -> anyhow::Result<crate::agent::AgentRunOutput> {
    let options = ProviderRunOptions {
        subagent_controls: None,
        settings: Some(settings),
        prompt: "finish current task",
        session: Some(session),
        cwd: temp.path(),
        output_sink: Some(sink),
        selected_primary_agent: None,
        cancellation,
        session_title_notifier: None,
        herdr_reporter: None,

        invocation_mode,
        disabled_tools: None,
        disabled_subagent_profiles: None,
        subagent_profile_discovery: None,
        mcp: None,
    };
    run_provider_once_streaming_with_steering(
        config,
        &[],
        &crate::skills::SkillDiscovery::default(),
        options,
        steering.unwrap_or_default(),
    )
}
mod compaction_continuation;
mod compaction_policy;
mod compaction_preflight;
mod primary_agent;
mod provider_preparation;
