use crate::{
    agent::load_compact_prompt,
    cancellation::AgentCancellation,
    config::{
        AuthState, CompactionVerificationSettings, EffectiveConfig, McPaths, Settings,
        TextVerbosity, load_effective_provider_selection,
    },
    context::{
        ContextBudget, ConversationReplayLimits, build_conversation_replay_from_events,
        project_provider_request_input_tokens,
    },
    providers::{
        ChatMessage, Provider, ProviderConversationItem, ProviderEvent, ProviderRequest,
        ProviderSelection,
    },
    sessions::{Session, SessionEvent, sanitize_compaction_summary},
};
use std::path::{Path, PathBuf};

#[derive(Clone)]
pub(crate) struct CompactSessionJob {
    pub(crate) active_config: EffectiveConfig,
    pub(crate) settings: Settings,
    pub(crate) session: Session,
    pub(crate) cwd: PathBuf,
    pub(crate) cancellation: AgentCancellation,
    pub(crate) custom_instructions: Option<String>,
    // Kept separate from user-provided `/compact` instructions so callers can add
    // provider-visible scope without changing custom-compaction semantics.
    pub(crate) additional_instructions: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CompactionResult {
    pub(crate) session_id: String,
    pub(crate) summary: String,
    pub(crate) provider: String,
    pub(crate) model: String,
    pub(crate) requested_service_tier: Option<String>,
    pub(crate) fast_outcome: crate::fast::FastOutcome,
    pub(crate) rotation_warning: Option<String>,
    pub(crate) verification_outcome: Option<String>,
}

pub(crate) fn compaction_success_message(result: &CompactionResult) -> String {
    format!(
        "compaction complete: session {}; older turns remain in JSONL history; future provider requests use summary boundary",
        result.session_id
    )
}

pub(crate) fn compact_session(job: CompactSessionJob) -> anyhow::Result<Option<CompactionResult>> {
    compact_session_observed(job, &mut |_, _| Ok(()))
}

pub(crate) enum CompactionObservation<'a> {
    RequestStarted,
    ProviderEvent(&'a ProviderEvent),
}

pub(crate) fn compact_session_observed(
    job: CompactSessionJob,
    observe: &mut dyn FnMut(&str, CompactionObservation<'_>) -> anyhow::Result<()>,
) -> anyhow::Result<Option<CompactionResult>> {
    let (active_provider, active_model) = active_compaction_defaults(&job.active_config);
    let compaction_config = job
        .settings
        .compaction
        .resolve_config(active_provider, active_model)
        .map_err(|message| anyhow::anyhow!(crate::output::redact_sensitive_text(&message)))?;
    let provider_config = compaction_effective_config(&job.active_config, &compaction_config)?;
    let selection = ProviderSelection::from_config(&provider_config)?;
    let provider = crate::providers::provider_from_selection_with_settings_for_workload(
        &provider_config,
        &selection,
        &job.cwd,
        &job.settings,
        crate::fast::FastWorkload::Compaction,
    )?;
    let budget = compaction_context_budget(
        &job.settings,
        &provider_config.paths,
        &selection.provider,
        &selection.model,
    );
    compact_session_with_provider_and_timeout_and_verification(
        CompactionProviderRun {
            paths: &provider_config.paths,
            session: &job.session,
            cwd: &job.cwd,
            provider_id: &selection.provider,
            model: &selection.model,
            provider: provider.as_ref(),
            context_budget: &budget,
            text_verbosity: job.settings.text_verbosity_for(&selection.provider),
            cancellation: &job.cancellation,
            custom_instructions: job.custom_instructions.as_deref(),
            additional_instructions: job.additional_instructions.as_deref(),
        },
        Some(job.settings.provider_stream.semantic_progress_timeout()),
        observe,
        &job.settings.jev.compaction_verification,
    )
}

pub(crate) fn refresh_active_auth_for_compaction_if_inherited(
    active_config: &mut EffectiveConfig,
    settings: &Settings,
    current_auth_state: &AuthState,
) -> anyhow::Result<Option<AuthState>> {
    if !compaction_inherits_active_provider(settings) {
        return Ok(None);
    }
    let auth_state =
        crate::config::refreshed_codex_auth_state(&active_config.paths, current_auth_state)?;
    active_config.auth = auth_state.credential().cloned();
    Ok(Some(auth_state))
}

fn compaction_inherits_active_provider(settings: &Settings) -> bool {
    settings.compaction.provider.is_none() && settings.compaction.model.is_none()
}

fn active_compaction_defaults(active_config: &EffectiveConfig) -> (&str, &str) {
    (
        active_config.provider_id(),
        active_config.model.as_deref().unwrap_or_else(|| {
            crate::providers::default_model_for_provider(active_config.provider_id())
        }),
    )
}

fn compaction_effective_config(
    active_config: &EffectiveConfig,
    compaction_config: &crate::config::CompactionConfig,
) -> anyhow::Result<EffectiveConfig> {
    let (active_provider, active_model) = active_compaction_defaults(active_config);
    if compaction_config.provider == active_provider && compaction_config.model == active_model {
        return Ok(active_config.clone());
    }
    load_effective_provider_selection(
        &active_config.paths,
        &compaction_config.provider,
        &compaction_config.model,
    )
}

fn compaction_context_budget(
    settings: &Settings,
    paths: &McPaths,
    provider: &str,
    model: &str,
) -> ContextBudget {
    let mut budget = settings.context.clone().unwrap_or_default();
    if let Some(context_window) =
        crate::model_catalog::cached_model_context_window(paths, provider, model)
    {
        budget.max_tokens = context_window;
    }
    budget.apply_model_override(provider, model);
    budget
}

pub(crate) struct CompactionProviderRun<'a> {
    pub(crate) paths: &'a McPaths,
    pub(crate) session: &'a Session,
    pub(crate) cwd: &'a Path,
    pub(crate) provider_id: &'a str,
    pub(crate) model: &'a str,
    pub(crate) provider: &'a dyn Provider,
    pub(crate) context_budget: &'a ContextBudget,
    pub(crate) text_verbosity: Option<TextVerbosity>,
    pub(crate) cancellation: &'a AgentCancellation,
    pub(crate) custom_instructions: Option<&'a str>,
    pub(crate) additional_instructions: Option<&'a str>,
}

#[cfg(test)]
pub(crate) fn compact_session_with_provider(
    run: CompactionProviderRun<'_>,
) -> anyhow::Result<Option<CompactionResult>> {
    compact_session_with_provider_and_timeout_inner(
        run,
        None,
        &mut |_, _| Ok(()),
        &CompactionVerificationSettings::default(),
    )
}

#[cfg(test)]
fn compact_session_with_provider_and_timeout(
    run: CompactionProviderRun<'_>,
    semantic_progress_timeout: Option<std::time::Duration>,
    observe: &mut dyn FnMut(&str, CompactionObservation<'_>) -> anyhow::Result<()>,
) -> anyhow::Result<Option<CompactionResult>> {
    compact_session_with_provider_and_timeout_inner(
        run,
        semantic_progress_timeout,
        observe,
        &CompactionVerificationSettings::default(),
    )
}

fn compact_session_with_provider_and_timeout_and_verification(
    run: CompactionProviderRun<'_>,
    semantic_progress_timeout: Option<std::time::Duration>,
    observe: &mut dyn FnMut(&str, CompactionObservation<'_>) -> anyhow::Result<()>,
    verification: &CompactionVerificationSettings,
) -> anyhow::Result<Option<CompactionResult>> {
    compact_session_with_provider_and_timeout_inner(
        run,
        semantic_progress_timeout,
        observe,
        verification,
    )
}

fn compact_session_with_provider_and_timeout_inner(
    run: CompactionProviderRun<'_>,
    semantic_progress_timeout: Option<std::time::Duration>,
    observe: &mut dyn FnMut(&str, CompactionObservation<'_>) -> anyhow::Result<()>,
    verification: &CompactionVerificationSettings,
) -> anyhow::Result<Option<CompactionResult>> {
    let session_snapshot = run.session.prepare_compaction_snapshot()?;
    let snapshot = run.session.read_events_tolerant_bounded(
        ConversationReplayLimits::default().max_lines,
        ConversationReplayLimits::default().max_bytes,
    )?;
    let cutoff_byte_offset = snapshot.cutoff_bytes;
    let snapshot_events = snapshot.events;
    let mut request = build_compaction_request_from_events(
        run.paths,
        run.session.id(),
        &snapshot_events,
        run.model,
        run.custom_instructions,
        run.additional_instructions,
    )?
    .with_text_verbosity(run.text_verbosity);
    if let Some(timeout) = semantic_progress_timeout {
        request = request.with_semantic_progress_timeout(timeout);
    }
    ensure_compaction_request_fits(&request, run.provider_id, run.context_budget)?;
    run.cancellation.check()?;
    let requested_service_tier = run.provider.requested_service_tier().map(str::to_string);
    let mut returned_service_tier = None;
    let cutoff_identity =
        crate::compaction_verification::cutoff_identity(&snapshot_events, cutoff_byte_offset)?;
    let mut attempt = 0_u8;
    let (summary, gate_result) = loop {
        run.cancellation.check()?;
        let mut raw_summary = String::new();
        observe(run.provider_id, CompactionObservation::RequestStarted)?;
        run.provider
            .stream_cancellable(request.clone(), run.cancellation, &mut |event| {
                run.cancellation.check()?;
                observe(
                    run.provider_id,
                    CompactionObservation::ProviderEvent(&event),
                )?;
                match event {
                    ProviderEvent::TextDelta(delta) => raw_summary.push_str(&delta),
                    ProviderEvent::ServiceTier(tier) => returned_service_tier = Some(tier.clone()),
                    _ => {}
                }
                run.cancellation.check()?;
                Ok(())
            })?;
        run.cancellation.check()?;
        let Some(summary) = sanitize_compaction_summary(&raw_summary) else {
            return Ok(None);
        };
        match crate::compaction_verification::verify_compaction_summary(
            verification,
            &snapshot_events,
            &cutoff_identity,
            &summary,
            attempt,
        ) {
            crate::compaction_verification::CompactionVerificationDecision::Accept(result) => {
                break (summary, result);
            }
            crate::compaction_verification::CompactionVerificationDecision::Regenerate {
                omissions,
                result,
            } => {
                attempt = 1;
                request.push_conversation_item(ProviderConversationItem::Message(ChatMessage::user(format!(
                    "Regenerate the summary once. Preserve these omitted categories using only recorded evidence: {}. Cutoff identity remains {cutoff_identity}. Prior gate result: {result}",
                    omissions.join(", ")
                ))));
            }
            crate::compaction_verification::CompactionVerificationDecision::Reject(message) => {
                anyhow::bail!(message);
            }
        }
    };
    let verification_outcome = crate::compaction_verification::display_outcome(&gate_result);
    let rotation_warning =
        match crate::sessions::record_session_compaction_at_byte_offset_with_snapshot_and_gate(
            run.session,
            run.cwd,
            &summary,
            run.provider_id,
            run.model,
            cutoff_byte_offset,
            session_snapshot,
            gate_result,
        ) {
            Ok(()) => None,
            Err(error) if error.committed_summary() == Some(summary.as_str()) => {
                Some(crate::output::sanitize_display_text(&format!(
                    "compaction checkpoint committed; rotation cleanup warning: {error}"
                )))
            }
            Err(error) => return Err(error.into()),
        };
    let fast_outcome = crate::fast::fast_outcome(
        requested_service_tier.as_deref(),
        returned_service_tier.as_deref(),
    );
    Ok(Some(CompactionResult {
        session_id: run.session.id().to_string(),
        summary,
        provider: run.provider_id.to_string(),
        model: run.model.to_string(),
        requested_service_tier,
        fast_outcome,
        rotation_warning,
        verification_outcome,
    }))
}

#[cfg(test)]
pub(crate) fn build_compaction_request(
    paths: &McPaths,
    session: &Session,
    model: &str,
    custom_instructions: Option<&str>,
) -> anyhow::Result<ProviderRequest> {
    let snapshot = session
        .read_events_tolerant_bounded(
            ConversationReplayLimits::default().max_lines,
            ConversationReplayLimits::default().max_bytes,
        )?
        .events;
    build_compaction_request_from_events(
        paths,
        session.id(),
        &snapshot,
        model,
        custom_instructions,
        None,
    )
}

pub(crate) fn build_compaction_request_from_events(
    paths: &McPaths,
    session_id: &str,
    events: &[SessionEvent],
    model: &str,
    custom_instructions: Option<&str>,
    additional_instructions: Option<&str>,
) -> anyhow::Result<ProviderRequest> {
    let prompt = load_compact_prompt(Some(&paths.prompts))?;
    let replay = build_conversation_replay_from_events(session_id, events);
    let mut conversation = Vec::with_capacity(replay.items.len() + 2);
    conversation.push(ProviderConversationItem::Message(ChatMessage::system(
        prompt,
    )));
    conversation.extend(replay.items);
    if let Some(note) =
        crate::sessions::effects::ExecutionEffects::from_events(session_id, events).provider_note()
    {
        conversation.push(ProviderConversationItem::Message(ChatMessage::user(note)));
    }
    let mut final_instruction = custom_instructions
        .map(str::trim)
        .filter(|instructions| !instructions.is_empty())
        .map(|instructions| {
            format!(
                "Produce the compacted continuation summary now. Apply these user instructions for this compaction: {instructions}"
            )
        })
        .unwrap_or_else(|| "Produce the compacted continuation summary now.".to_string());
    if let Some(additional_instructions) = additional_instructions
        .map(str::trim)
        .filter(|instructions| !instructions.is_empty())
    {
        final_instruction.push_str("\n\n");
        final_instruction.push_str(additional_instructions);
    }
    conversation.push(ProviderConversationItem::Message(ChatMessage::user(
        final_instruction,
    )));
    Ok(
        ProviderRequest::from_conversation_without_tools(model.to_string(), conversation)
            .with_conversation_id(crate::providers::conversation_id_for_session(session_id)),
    )
}

fn ensure_compaction_request_fits(
    request: &ProviderRequest,
    provider_id: &str,
    context_budget: &ContextBudget,
) -> anyhow::Result<()> {
    if !context_budget.enabled {
        return Ok(());
    }
    let estimated_tokens = project_provider_request_input_tokens(provider_id, request).tokens;
    let threshold = context_budget.threshold_tokens();
    if estimated_tokens <= threshold {
        return Ok(());
    }
    anyhow::bail!(
        "compaction request is estimated at {estimated_tokens} tokens, exceeding threshold {threshold} tokens (max_tokens={}, reserve_tokens={}); no checkpoint was written; choose a larger compaction model or start /new",
        context_budget.max_tokens,
        context_budget.reserve_tokens
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        config::{McPaths, ProviderCredential},
        providers::ProviderToolResult,
        sessions::{SessionEvent, SessionManager},
    };
    use serde_json::json;
    use std::{
        io::{Read, Write},
        net::{TcpListener, TcpStream},
        sync::{Arc, Mutex, atomic::AtomicBool},
        time::Duration,
    };
    use tempfile::TempDir;

    struct CapturingProvider {
        request: Mutex<Option<ProviderRequest>>,
        deltas: Vec<&'static str>,
        error: Option<&'static str>,
    }

    struct AppendingProvider {
        request: Mutex<Option<ProviderRequest>>,
        session: Session,
        cwd: PathBuf,
    }

    impl Provider for CapturingProvider {
        fn stream_cancellable(
            &self,
            request: ProviderRequest,
            _cancellation: &AgentCancellation,
            on_event: &mut dyn FnMut(ProviderEvent) -> anyhow::Result<()>,
        ) -> anyhow::Result<()> {
            *self.request.lock().unwrap() = Some(request);
            if let Some(error) = self.error {
                anyhow::bail!(error);
            }
            for delta in &self.deltas {
                on_event(ProviderEvent::TextDelta((*delta).to_string()))?;
            }
            on_event(ProviderEvent::Done)
        }
    }

    impl Provider for AppendingProvider {
        fn stream_cancellable(
            &self,
            request: ProviderRequest,
            _cancellation: &AgentCancellation,
            on_event: &mut dyn FnMut(ProviderEvent) -> anyhow::Result<()>,
        ) -> anyhow::Result<()> {
            *self.request.lock().unwrap() = Some(request);
            append_event(
                &self.session,
                &self.cwd,
                "user_input",
                json!({"text":"CONCURRENT_APPEND_AFTER_SNAPSHOT"}),
            );
            on_event(ProviderEvent::TextDelta("summary".to_string()))?;
            on_event(ProviderEvent::Done)
        }
    }

    fn append_event(session: &Session, cwd: &Path, event_type: &str, payload: serde_json::Value) {
        session
            .append(&SessionEvent::new(
                event_type,
                session.id().to_string(),
                cwd.to_path_buf(),
                payload,
            ))
            .unwrap();
    }

    fn read_http_request(stream: &mut TcpStream) -> anyhow::Result<()> {
        const MAX_REQUEST_BYTES: usize = 1_048_576;
        stream.set_read_timeout(Some(Duration::from_secs(2)))?;
        let mut buffer = Vec::new();

        let header_end = read_until(&mut buffer, stream, b"\r\n\r\n", MAX_REQUEST_BYTES)?;
        let headers = std::str::from_utf8(&buffer[..header_end])?;
        let mut content_length = None;
        let mut chunked = false;
        for line in headers.split("\r\n").skip(1) {
            let (name, value) = line
                .split_once(':')
                .ok_or_else(|| anyhow::anyhow!("malformed HTTP header"))?;
            if name.eq_ignore_ascii_case("content-length") {
                if content_length.is_some() {
                    anyhow::bail!("duplicate Content-Length header");
                }
                content_length = Some(
                    value
                        .trim()
                        .parse::<usize>()
                        .map_err(|_| anyhow::anyhow!("malformed Content-Length header"))?,
                );
            } else if name.eq_ignore_ascii_case("transfer-encoding") {
                chunked = value
                    .split(',')
                    .any(|encoding| encoding.trim().eq_ignore_ascii_case("chunked"));
            }
        }

        if !chunked && content_length.is_none() {
            anyhow::bail!("missing HTTP request body framing");
        }
        if chunked {
            let mut position = header_end + 4;
            loop {
                let line_end = read_line_at(&mut buffer, stream, &mut position, MAX_REQUEST_BYTES)?;
                let line = std::str::from_utf8(&buffer[position..line_end])?;
                let size_text = line.split(';').next().unwrap_or("").trim();
                let size = usize::from_str_radix(size_text, 16)
                    .map_err(|_| anyhow::anyhow!("malformed chunk size"))?;
                position = line_end + 2;
                if size == 0 {
                    loop {
                        let trailer_end =
                            read_line_at(&mut buffer, stream, &mut position, MAX_REQUEST_BYTES)?;
                        if trailer_end == position {
                            return Ok(());
                        }
                        let trailer = std::str::from_utf8(&buffer[position..trailer_end])?;
                        if !trailer.contains(':') {
                            anyhow::bail!("malformed chunk trailer");
                        }
                        position = trailer_end + 2;
                    }
                }
                read_range(&mut buffer, stream, &mut position, size, MAX_REQUEST_BYTES)?;
                read_range(&mut buffer, stream, &mut position, 2, MAX_REQUEST_BYTES)?;
                if &buffer[position - 2..position] != b"\r\n" {
                    anyhow::bail!("chunk data missing CRLF");
                }
            }
        }

        let Some(content_length) = content_length else {
            return Ok(());
        };
        let body_start = header_end + 4;
        if buffer.len() < body_start {
            anyhow::bail!("HTTP request body starts beyond buffered data");
        }
        let already_read = buffer.len() - body_start;
        if already_read > content_length {
            anyhow::bail!("HTTP request contains bytes beyond Content-Length");
        }
        let mut position = buffer.len();
        read_range(
            &mut buffer,
            stream,
            &mut position,
            content_length - already_read,
            MAX_REQUEST_BYTES,
        )?;
        Ok(())
    }

    fn read_until(
        buffer: &mut Vec<u8>,
        stream: &mut TcpStream,
        delimiter: &[u8],
        max_bytes: usize,
    ) -> anyhow::Result<usize> {
        loop {
            if let Some(position) = buffer
                .windows(delimiter.len())
                .position(|window| window == delimiter)
            {
                return Ok(position);
            }
            read_more(buffer, stream, max_bytes)?;
        }
    }

    fn read_line_at(
        buffer: &mut Vec<u8>,
        stream: &mut TcpStream,
        position: &mut usize,
        max_bytes: usize,
    ) -> anyhow::Result<usize> {
        loop {
            if let Some(offset) = buffer[*position..]
                .windows(2)
                .position(|window| window == b"\r\n")
            {
                return Ok(*position + offset);
            }
            read_more(buffer, stream, max_bytes)?;
        }
    }

    fn read_range(
        buffer: &mut Vec<u8>,
        stream: &mut TcpStream,
        position: &mut usize,
        length: usize,
        max_bytes: usize,
    ) -> anyhow::Result<()> {
        let end = position
            .checked_add(length)
            .ok_or_else(|| anyhow::anyhow!("HTTP request length overflow"))?;
        while buffer.len() < end {
            read_more(buffer, stream, max_bytes)?;
        }
        *position = end;
        Ok(())
    }

    fn read_more(
        buffer: &mut Vec<u8>,
        stream: &mut TcpStream,
        max_bytes: usize,
    ) -> anyhow::Result<()> {
        if buffer.len() >= max_bytes {
            anyhow::bail!("HTTP request exceeds test helper limit");
        }
        let mut chunk = [0_u8; 8_192];
        let read = stream.read(&mut chunk)?;
        if read == 0 {
            anyhow::bail!("premature EOF while reading HTTP request");
        }
        buffer.extend_from_slice(&chunk[..read]);
        if buffer.len() > max_bytes {
            anyhow::bail!("HTTP request exceeds test helper limit");
        }
        Ok(())
    }

    fn start_sse_server(
        summary: &'static str,
    ) -> (String, std::thread::JoinHandle<anyhow::Result<()>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept()?;
            read_http_request(&mut stream)?;
            let payload = format!("data: {{\"delta\":\"{summary}\"}}\n\ndata: [DONE]\n\n");
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                payload.len(),
                payload
            );
            stream.write_all(response.as_bytes())?;
            Ok(())
        });
        (format!("http://{addr}/v1"), handle)
    }

    #[test]
    fn read_http_request_accepts_fragmented_content_length() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            read_http_request(&mut stream)
        });
        let mut client = TcpStream::connect(address).unwrap();
        for part in [
            b"POST / HTTP/1.1\r\nContent-Length: 6\r\n\r\n".as_slice(),
            b"ab".as_slice(),
            b"cdef".as_slice(),
        ] {
            client.write_all(part).unwrap();
        }
        drop(client);
        server.join().unwrap().unwrap();
    }

    #[test]
    fn read_http_request_accepts_chunk_extensions_trailers_and_terminator_bytes() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            read_http_request(&mut stream)
        });
        let mut client = TcpStream::connect(address).unwrap();
        for part in [
            b"POST / HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n8;ext=yes\r\n".as_slice(),
            b"abc0\r\n\r\n\r\n3\r\n".as_slice(),
            b"xyz\r\n0\r\nX-Test: yes\r\n\r\n".as_slice(),
        ] {
            client.write_all(part).unwrap();
        }
        drop(client);
        server.join().unwrap().unwrap();
    }

    #[test]
    fn compaction_context_budget_uses_cached_window_and_preserves_reserve() {
        let temp = TempDir::new().unwrap();
        let paths = McPaths::from_root(temp.path().join("mc"));
        let mut entry = crate::model_catalog::ModelCatalogEntry::new_codex("gpt-test");
        entry.context_window = Some(196_000);
        crate::model_catalog::write_catalog_cache(
            &paths,
            crate::providers::OPENAI_CODEX_PROVIDER,
            &[entry],
        )
        .unwrap();
        let settings = Settings {
            context: Some(ContextBudget {
                enabled: true,
                max_tokens: 128_000,
                reserve_tokens: 40_000,
                keep_recent_tokens: 20_000,
                ..ContextBudget::default()
            }),
            ..Settings::default()
        };

        let budget = compaction_context_budget(
            &settings,
            &paths,
            crate::providers::OPENAI_CODEX_PROVIDER,
            "gpt-test",
        );

        assert_eq!(budget.max_tokens, 196_000);
        assert_eq!(budget.reserve_tokens, 40_000);
        assert!(budget.enabled);
        assert_eq!(budget.keep_recent_tokens, 20_000);
    }

    #[test]
    fn compaction_context_budget_model_override_wins_after_cached_window() {
        let temp = TempDir::new().unwrap();
        let paths = McPaths::from_root(temp.path().join("mc"));
        let mut entry = crate::model_catalog::ModelCatalogEntry::new_codex("gpt-test");
        entry.context_window = Some(196_000);
        crate::model_catalog::write_catalog_cache(
            &paths,
            crate::providers::OPENAI_CODEX_PROVIDER,
            &[entry],
        )
        .unwrap();
        let settings = Settings {
            context: Some(ContextBudget {
                max_tokens: 128_000,
                reserve_tokens: 16_384,
                model_overrides: std::collections::BTreeMap::from([(
                    "openai-codex/gpt-test".to_string(),
                    crate::context::ContextBudgetOverride {
                        max_tokens: Some(400_000),
                        reserve_tokens: Some(32_000),
                        keep_recent_tokens: None,
                    },
                )]),
                ..ContextBudget::default()
            }),
            ..Settings::default()
        };

        let budget = compaction_context_budget(
            &settings,
            &paths,
            crate::providers::OPENAI_CODEX_PROVIDER,
            "gpt-test",
        );

        assert_eq!(budget.max_tokens, 400_000);
        assert_eq!(budget.reserve_tokens, 32_000);
        assert_eq!(
            budget.keep_recent_tokens,
            ContextBudget::default().keep_recent_tokens
        );
    }

    #[test]
    fn compact_session_uses_cached_compaction_model_window_end_to_end() {
        let temp = TempDir::new().unwrap();
        let paths = McPaths::from_root(temp.path().join("mc"));
        let (base_url, server) = start_sse_server("cached summary");
        let settings = Settings {
            compaction: crate::config::CompactionSettings {
                provider: Some("local-provider".to_string()),
                model: Some("summary-model".to_string()),
                ..crate::config::CompactionSettings::default()
            },
            custom_providers: std::collections::BTreeMap::from([(
                "local-provider".to_string(),
                crate::config::make_custom_provider_config("Local", &base_url, "").unwrap(),
            )]),
            ..Settings::default()
        };
        crate::config::write_settings(&paths, &settings).unwrap();
        let mut entry =
            crate::model_catalog::ModelCatalogEntry::new("local-provider", "summary-model");
        entry.context_window = Some(196_000);
        crate::model_catalog::write_catalog_cache_for_configured_provider(
            &paths,
            "local-provider",
            &[entry],
        )
        .unwrap();
        let manager = SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        let text = "x".repeat(10_000);
        append_event(&session, temp.path(), "user_input", json!({"text": text}));
        append_event(
            &session,
            temp.path(),
            "assistant_output",
            json!({"text":"ack"}),
        );
        let request = build_compaction_request(&paths, &session, "summary-model", None).unwrap();
        let default_error = ensure_compaction_request_fits(
            &request,
            "local-provider",
            &ContextBudget {
                max_tokens: 1,
                reserve_tokens: 0,
                ..ContextBudget::default()
            },
        )
        .unwrap_err()
        .to_string();
        assert!(
            default_error.contains("compaction request is estimated"),
            "{default_error}"
        );
        let budget =
            compaction_context_budget(&settings, &paths, "local-provider", "summary-model");
        ensure_compaction_request_fits(&request, "local-provider", &budget).unwrap();
        let active = EffectiveConfig {
            provider: Some(crate::providers::OPENAI_CODEX_PROVIDER.to_string()),
            model: Some("active-model".to_string()),
            no_color: false,
            file_autocomplete_respects_gitignore: true,
            custom_providers: std::collections::BTreeMap::new(),
            thinking_level: crate::thinking::ThinkingLevel::Default,
            auth: None,
            paths: paths.clone(),
        };

        let result = compact_session(CompactSessionJob {
            active_config: active,
            settings,
            session: session.clone(),
            cwd: temp.path().to_path_buf(),
            cancellation: AgentCancellation::default(),
            custom_instructions: None,
            additional_instructions: None,
        })
        .unwrap()
        .unwrap();
        server.join().unwrap().unwrap();

        assert_eq!(result.summary, "cached summary");
        assert_eq!(result.provider, "local-provider");
        assert_eq!(result.model, "summary-model");
        let events = session.read_events().unwrap();
        assert_eq!(events.last().unwrap().event_type, "compaction");
        assert_eq!(events.last().unwrap().payload["provider"], "local-provider");
        assert_eq!(events.last().unwrap().payload["model"], "summary-model");
    }

    #[test]
    fn compaction_request_uses_prompt_replay_tool_items_and_no_tools() {
        let temp = TempDir::new().unwrap();
        let paths = McPaths::from_root(temp.path().join("mc"));
        let manager = SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        append_event(
            &session,
            temp.path(),
            "user_input",
            json!({"text":"inspect"}),
        );
        append_event(
            &session,
            temp.path(),
            "tool_call",
            json!({"id":"call_1","name":"read","arguments":{"path":"a.txt"}}),
        );
        append_event(
            &session,
            temp.path(),
            "tool_result",
            json!({"call_id":"call_1","result":{"tool_name":"read","success":true,"content":"file text"}}),
        );
        append_event(
            &session,
            temp.path(),
            "assistant_output",
            json!({"text":"done"}),
        );

        let request = build_compaction_request(&paths, &session, "compact-model", None).unwrap();

        assert_eq!(request.model, "compact-model");
        assert!(!request.tools_enabled());
        assert!(matches!(
            &request.conversation_items()[0],
            ProviderConversationItem::Message(message)
                if message.role == crate::providers::MessageRole::System
                    && message.content.contains("continuation-ready summary")
        ));
        assert!(request.conversation_items().iter().any(|item| matches!(
            item,
            ProviderConversationItem::ResponseItem(value)
                if value.get("call_id").and_then(serde_json::Value::as_str) == Some("call_1")
        )));
        assert!(request.conversation_items().iter().any(|item| matches!(
            item,
            ProviderConversationItem::ToolResult(ProviderToolResult { output, .. }) if output == "file text"
        )));
        let final_instruction = request.messages().into_iter().last().unwrap().content;
        assert_eq!(
            final_instruction,
            "Produce the compacted continuation summary now."
        );
        assert!(!final_instruction.contains("authoritative-subagent-task-scope"));
    }

    #[test]
    fn compaction_request_includes_additional_scope_without_merging_custom_instructions() {
        let temp = TempDir::new().unwrap();
        let paths = McPaths::from_root(temp.path().join("mc"));
        let scope = r#"{"directive":"The original task payload is authoritative; summarize only that task; do not include unrelated work or tasks.","original_task":{"intent":"child task","agent":null,"identity":null,"context":null,"cwd":null}}"#;

        let request = build_compaction_request_from_events(
            &paths,
            "child-session",
            &[],
            "compact-model",
            Some("user custom compaction instruction"),
            Some(scope),
        )
        .unwrap();
        let final_instruction = request.messages().into_iter().last().unwrap().content;

        assert!(
            final_instruction.contains(
                "Apply these user instructions for this compaction: user custom compaction instruction"
            ),
            "{final_instruction}"
        );
        assert!(
            final_instruction.contains("\"original_task\""),
            "{final_instruction}"
        );
        assert!(
            final_instruction.contains("do not include unrelated work"),
            "{final_instruction}"
        );
    }

    #[test]
    fn compaction_provider_run_threads_text_verbosity_to_request() {
        let temp = TempDir::new().unwrap();
        let paths = McPaths::from_root(temp.path().join("mc"));
        let manager = SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        append_event(&session, temp.path(), "user_input", json!({"text":"work"}));
        let provider = CapturingProvider {
            request: Mutex::new(None),
            deltas: vec!["summary"],
            error: None,
        };

        compact_session_with_provider(CompactionProviderRun {
            paths: &paths,
            session: &session,
            cwd: temp.path(),
            provider_id: "local",
            model: "compact-model",
            provider: &provider,
            context_budget: &ContextBudget::default(),
            text_verbosity: Some(TextVerbosity::Medium),
            cancellation: &AgentCancellation::default(),
            custom_instructions: None,
            additional_instructions: None,
        })
        .unwrap()
        .unwrap();

        let request = provider.request.lock().unwrap().clone().unwrap();
        assert_eq!(request.text_verbosity(), Some(TextVerbosity::Medium));
    }

    #[test]
    fn automatic_compaction_threads_semantic_progress_timeout_to_request() {
        let temp = TempDir::new().unwrap();
        let paths = McPaths::from_root(temp.path().join("mc"));
        let manager = SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        append_event(&session, temp.path(), "user_input", json!({"text":"work"}));
        let provider = CapturingProvider {
            request: Mutex::new(None),
            deltas: vec!["summary"],
            error: None,
        };
        let timeout = Duration::from_secs(17);

        compact_session_with_provider_and_timeout(
            CompactionProviderRun {
                paths: &paths,
                session: &session,
                cwd: temp.path(),
                provider_id: "local",
                model: "compact-model",
                provider: &provider,
                context_budget: &ContextBudget::default(),
                text_verbosity: None,
                cancellation: &AgentCancellation::default(),
                additional_instructions: None,
                custom_instructions: None,
            },
            Some(timeout),
            &mut |_, _| Ok(()),
        )
        .unwrap()
        .unwrap();

        let request = provider.request.lock().unwrap().clone().unwrap();
        assert_eq!(request.semantic_progress_timeout(), Some(timeout));
    }

    #[test]
    fn compaction_uses_one_bounded_snapshot_for_request_and_cutoff() {
        let temp = TempDir::new().unwrap();
        let paths = McPaths::from_root(temp.path().join("mc"));
        let manager = SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        append_event(
            &session,
            temp.path(),
            "user_input",
            json!({"text":"SNAPSHOT_ONLY"}),
        );
        let provider = AppendingProvider {
            request: Mutex::new(None),
            session: session.clone(),
            cwd: temp.path().to_path_buf(),
        };

        compact_session_with_provider(CompactionProviderRun {
            paths: &paths,
            session: &session,
            cwd: temp.path(),
            provider_id: "local",
            model: "compact-model",
            provider: &provider,
            context_budget: &ContextBudget::default(),
            text_verbosity: Some(TextVerbosity::Low),
            cancellation: &AgentCancellation::default(),
            custom_instructions: None,
            additional_instructions: None,
        })
        .unwrap()
        .unwrap();

        let request = provider.request.lock().unwrap().clone().unwrap();
        let request_items = request.conversation_items();
        let material = crate::context::conversation_cache_material(
            "local",
            "compact-model",
            "",
            request_items.as_ref(),
        );
        assert!(material.contains("SNAPSHOT_ONLY"));
        assert!(!material.contains("CONCURRENT_APPEND_AFTER_SNAPSHOT"));
        let events = session.read_events().unwrap();
        assert_eq!(events.len(), 2);
        assert_eq!(events.last().unwrap().event_type, "user_input");
        assert_eq!(events[0].event_type, "compaction");
        assert_eq!(events[0].payload["cutoff_event_count"], 0);
    }

    #[test]
    fn compaction_persists_non_empty_summary_only_after_provider_success() {
        let temp = TempDir::new().unwrap();
        let paths = McPaths::from_root(temp.path().join("mc"));
        let manager = SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        append_event(&session, temp.path(), "user_input", json!({"text":"work"}));
        let provider = CapturingProvider {
            request: Mutex::new(None),
            deltas: vec![" summary ", "text "],
            error: None,
        };

        let result = compact_session_with_provider(CompactionProviderRun {
            paths: &paths,
            session: &session,
            cwd: temp.path(),
            provider_id: "local",
            model: "compact-model",
            provider: &provider,
            context_budget: &ContextBudget::default(),
            text_verbosity: Some(TextVerbosity::Low),
            cancellation: &AgentCancellation::default(),
            custom_instructions: None,
            additional_instructions: None,
        })
        .unwrap()
        .unwrap();

        assert_eq!(result.summary, "summary text");
        let events = session.read_events().unwrap();
        assert_eq!(events.last().unwrap().event_type, "compaction");
        assert_eq!(events.last().unwrap().payload["summary"], "summary text");
        assert_eq!(events.last().unwrap().payload["provider"], "local");
        assert_eq!(events.last().unwrap().payload["model"], "compact-model");
        assert_eq!(events.last().unwrap().payload["cutoff_event_count"], 0);
    }

    #[test]
    fn compaction_zero_event_failure_records_pending_usage_after_preflight() {
        use crate::{agent::AgentOutputSink, output::OutputEvent};

        #[derive(Default)]
        struct UsageSink(Vec<OutputEvent>);
        impl AgentOutputSink for UsageSink {
            fn assistant_delta(&mut self, _: &str) -> anyhow::Result<()> {
                Ok(())
            }
            fn tool_block(&mut self, _: &str) -> anyhow::Result<()> {
                Ok(())
            }
            fn output_event(&mut self, event: OutputEvent) -> anyhow::Result<()> {
                self.0.push(event);
                Ok(())
            }
        }

        let temp = TempDir::new().unwrap();
        let paths = McPaths::from_root(temp.path().join("mc"));
        let session = SessionManager::new(temp.path().join("sessions"))
            .create()
            .unwrap();
        append_event(&session, temp.path(), "user_input", json!({"text":"work"}));
        for preflight_rejected in [false, true] {
            let provider = CapturingProvider {
                request: Mutex::new(None),
                deltas: vec![],
                error: Some("provider failed before first event"),
            };
            let mut budget = ContextBudget::default();
            if preflight_rejected {
                budget.max_tokens = 1;
            }
            let mut sink = UsageSink::default();
            let mut usage = crate::agent::provider_stream::CompactionUsage::default();
            let error = compact_session_with_provider_and_timeout(
                CompactionProviderRun {
                    paths: &paths,
                    session: &session,
                    cwd: temp.path(),
                    provider_id: "local",
                    model: "compact-model",
                    provider: &provider,
                    context_budget: &budget,
                    text_verbosity: None,
                    cancellation: &AgentCancellation::default(),
                    custom_instructions: None,
                    additional_instructions: None,
                },
                None,
                &mut |provider_id, observation| {
                    assert!(matches!(observation, CompactionObservation::RequestStarted));
                    assert!(provider.request.lock().unwrap().is_none());
                    usage.observe(provider_id, observation, 7, &mut Some(&mut sink))
                },
            )
            .unwrap_err();
            assert_eq!(
                provider.request.lock().unwrap().is_none(),
                preflight_rejected
            );
            assert_eq!(usage.total, None);
            if preflight_rejected {
                assert!(sink.0.is_empty());
            } else {
                assert!(
                    error
                        .to_string()
                        .contains("provider failed before first event")
                );
                assert!(matches!(
                    sink.0.as_slice(),
                    [OutputEvent::UsageSnapshot {
                        request_sequence: 7,
                        final_usage: false,
                        ..
                    }]
                ));
            }
            assert_eq!(session.read_events().unwrap().len(), 1);
        }
    }

    #[test]
    fn compaction_empty_summary_and_provider_error_do_not_write_checkpoint() {
        let temp = TempDir::new().unwrap();
        let paths = McPaths::from_root(temp.path().join("mc"));
        let manager = SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        append_event(&session, temp.path(), "user_input", json!({"text":"work"}));
        let empty_provider = CapturingProvider {
            request: Mutex::new(None),
            deltas: vec![" \n\t "],
            error: None,
        };

        assert!(
            compact_session_with_provider(CompactionProviderRun {
                paths: &paths,
                session: &session,
                cwd: temp.path(),
                provider_id: "local",
                model: "compact-model",
                provider: &empty_provider,
                context_budget: &ContextBudget::default(),
                text_verbosity: Some(TextVerbosity::Low),
                cancellation: &AgentCancellation::default(),
                custom_instructions: None,
                additional_instructions: None,
            })
            .unwrap()
            .is_none()
        );
        assert_eq!(session.read_events().unwrap().len(), 1);

        let error_provider = CapturingProvider {
            request: Mutex::new(None),
            deltas: vec![],
            error: Some("provider failed"),
        };
        assert!(
            compact_session_with_provider(CompactionProviderRun {
                paths: &paths,
                session: &session,
                cwd: temp.path(),
                provider_id: "local",
                model: "compact-model",
                provider: &error_provider,
                context_budget: &ContextBudget::default(),
                text_verbosity: Some(TextVerbosity::Low),
                cancellation: &AgentCancellation::default(),
                custom_instructions: None,
                additional_instructions: None,
            })
            .is_err()
        );
        assert_eq!(session.read_events().unwrap().len(), 1);
    }

    #[test]
    fn compaction_over_budget_fails_before_provider_and_checkpoint() {
        let temp = TempDir::new().unwrap();
        let paths = McPaths::from_root(temp.path().join("mc"));
        let manager = SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        append_event(
            &session,
            temp.path(),
            "user_input",
            json!({"text":"x".repeat(1000)}),
        );
        let provider = CapturingProvider {
            request: Mutex::new(None),
            deltas: vec!["summary"],
            error: None,
        };
        let budget = ContextBudget {
            enabled: true,
            max_tokens: 4,
            reserve_tokens: 1,
            keep_recent_tokens: 1,
            ..ContextBudget::default()
        };

        let error = compact_session_with_provider(CompactionProviderRun {
            paths: &paths,
            session: &session,
            cwd: temp.path(),
            provider_id: "local",
            model: "compact-model",
            provider: &provider,
            context_budget: &budget,
            text_verbosity: Some(TextVerbosity::Low),
            cancellation: &AgentCancellation::default(),
            custom_instructions: None,
            additional_instructions: None,
        })
        .unwrap_err()
        .to_string();

        assert!(error.contains("compaction request is estimated"), "{error}");
        assert!(provider.request.lock().unwrap().is_none());
        assert_eq!(session.read_events().unwrap().len(), 1);
    }

    #[test]
    fn additional_compaction_instructions_count_toward_budget_before_provider_and_checkpoint() {
        let temp = TempDir::new().unwrap();
        let paths = McPaths::from_root(temp.path().join("mc"));
        let manager = SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        append_event(&session, temp.path(), "user_input", json!({"text":"work"}));
        let additional = "authoritative task payload ".repeat(4_000);
        let base_request =
            build_compaction_request(&paths, &session, "compact-model", None).unwrap();
        let scoped_request = build_compaction_request_from_events(
            &paths,
            session.id(),
            &session.read_events().unwrap(),
            "compact-model",
            None,
            Some(&additional),
        )
        .unwrap();
        let base_tokens = project_provider_request_input_tokens("local", &base_request).tokens;
        let scoped_tokens = project_provider_request_input_tokens("local", &scoped_request).tokens;
        assert!(scoped_tokens > base_tokens);
        let budget = ContextBudget {
            enabled: true,
            max_tokens: scoped_tokens - 1,
            reserve_tokens: 0,
            ..ContextBudget::default()
        };
        ensure_compaction_request_fits(&base_request, "local", &budget).unwrap();

        let provider = CapturingProvider {
            request: Mutex::new(None),
            deltas: vec!["summary"],
            error: None,
        };
        let error = compact_session_with_provider(CompactionProviderRun {
            paths: &paths,
            session: &session,
            cwd: temp.path(),
            provider_id: "local",
            model: "compact-model",
            provider: &provider,
            context_budget: &budget,
            text_verbosity: None,
            cancellation: &AgentCancellation::default(),
            custom_instructions: None,
            additional_instructions: Some(&additional),
        })
        .unwrap_err()
        .to_string();

        assert!(error.contains("compaction request is estimated"), "{error}");
        assert!(provider.request.lock().unwrap().is_none());
        assert_eq!(session.read_events().unwrap().len(), 1);
    }
    #[test]
    fn compaction_cancellation_before_stream_does_not_call_provider() {
        let temp = TempDir::new().unwrap();
        let paths = McPaths::from_root(temp.path().join("mc"));
        let manager = SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        append_event(&session, temp.path(), "user_input", json!({"text":"work"}));
        let provider = CapturingProvider {
            request: Mutex::new(None),
            deltas: vec!["summary"],
            error: None,
        };
        let canceled = Arc::new(AtomicBool::new(true));

        let error = compact_session_with_provider(CompactionProviderRun {
            paths: &paths,
            session: &session,
            cwd: temp.path(),
            provider_id: "local",
            model: "compact-model",
            provider: &provider,
            context_budget: &ContextBudget::default(),
            text_verbosity: Some(TextVerbosity::Low),
            cancellation: &AgentCancellation::new(canceled),
            custom_instructions: None,
            additional_instructions: None,
        })
        .unwrap_err();

        assert!(crate::cancellation::is_run_canceled(&error));
        assert!(provider.request.lock().unwrap().is_none());
        assert_eq!(session.read_events().unwrap().len(), 1);
    }

    #[test]
    fn compaction_active_auth_refresh_is_only_required_when_inheriting_active_provider() {
        let temp = TempDir::new().unwrap();
        let paths = McPaths::from_root(temp.path().join("mc"));
        let mut active = EffectiveConfig {
            provider: Some(crate::providers::OPENAI_CODEX_PROVIDER.to_string()),
            model: Some("active-model".to_string()),
            no_color: false,
            file_autocomplete_respects_gitignore: true,
            custom_providers: std::collections::BTreeMap::new(),
            thinking_level: crate::thinking::ThinkingLevel::Default,
            auth: None,
            paths,
        };
        let current_auth = AuthState::Missing {
            provider: crate::providers::OPENAI_CODEX_PROVIDER.to_string(),
        };
        let override_settings = Settings {
            compaction: crate::config::CompactionSettings {
                provider: Some("local-provider".to_string()),
                model: Some("summary-model".to_string()),
                ..crate::config::CompactionSettings::default()
            },
            ..Settings::default()
        };

        let skipped = refresh_active_auth_for_compaction_if_inherited(
            &mut active,
            &override_settings,
            &current_auth,
        )
        .unwrap();

        assert!(skipped.is_none());
        assert!(active.auth.is_none());
        let error = refresh_active_auth_for_compaction_if_inherited(
            &mut active,
            &Settings::default(),
            &current_auth,
        )
        .unwrap_err()
        .to_string();
        assert!(
            error.contains("missing OAuth auth for provider 'openai-codex'"),
            "{error}"
        );
    }

    #[test]
    fn compact_session_uses_compaction_override_without_active_auth() {
        let temp = TempDir::new().unwrap();
        let paths = McPaths::from_root(temp.path().join("mc"));
        let (base_url, server) = start_sse_server("override summary");
        let settings = Settings {
            compaction: crate::config::CompactionSettings {
                provider: Some("local-provider".to_string()),
                model: Some("summary-model".to_string()),
                ..crate::config::CompactionSettings::default()
            },
            custom_providers: std::collections::BTreeMap::from([(
                "local-provider".to_string(),
                crate::config::make_custom_provider_config("Local", &base_url, "").unwrap(),
            )]),
            ..Settings::default()
        };
        crate::config::write_settings(&paths, &settings).unwrap();
        let manager = SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        append_event(&session, temp.path(), "user_input", json!({"text":"work"}));
        let active = EffectiveConfig {
            provider: Some(crate::providers::OPENAI_CODEX_PROVIDER.to_string()),
            model: Some("active-model".to_string()),
            no_color: false,
            file_autocomplete_respects_gitignore: true,
            custom_providers: std::collections::BTreeMap::new(),
            thinking_level: crate::thinking::ThinkingLevel::Default,
            auth: None,
            paths: paths.clone(),
        };

        let result = compact_session(CompactSessionJob {
            active_config: active,
            settings,
            session: session.clone(),
            cwd: temp.path().to_path_buf(),
            cancellation: AgentCancellation::default(),
            custom_instructions: None,
            additional_instructions: None,
        })
        .unwrap()
        .unwrap();
        server.join().unwrap().unwrap();

        assert_eq!(result.summary, "override summary");
        assert_eq!(result.provider, "local-provider");
        assert_eq!(result.model, "summary-model");
        let events = session.read_events().unwrap();
        assert_eq!(events.last().unwrap().payload["provider"], "local-provider");
        assert_eq!(events.last().unwrap().payload["model"], "summary-model");
    }

    #[test]
    fn compact_session_resolves_override_settings() {
        let temp = TempDir::new().unwrap();
        let active = EffectiveConfig {
            provider: Some("local".to_string()),
            model: Some("active-model".to_string()),
            no_color: false,
            file_autocomplete_respects_gitignore: true,
            custom_providers: std::collections::BTreeMap::new(),
            thinking_level: crate::thinking::ThinkingLevel::Default,
            auth: Some(ProviderCredential::NoAuth),
            paths: McPaths::from_root(temp.path().join("mc")),
        };
        let settings = Settings::default();

        let config = settings
            .compaction
            .resolve_config(active.provider_id(), active.model.as_deref().unwrap())
            .unwrap();

        assert_eq!(config.provider, "local");
        assert_eq!(config.model, "active-model");
    }
}
