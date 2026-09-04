#[cfg(test)]
use super::dispatcher::{ServiceDispatcher, ServiceSnapshot};
use super::{
    coordinator::{ServiceCoordinator, ServiceWorkerOutput},
    dispatcher::{ServiceOutbound, ServiceTransportCapabilities},
    protocol,
    turns::{ServiceRuntime, TurnWorkerMessage},
};
use crossbeam_channel::{Receiver, Sender, bounded};
use std::io::{self, BufRead, BufReader, BufWriter, Write};
use std::sync::Arc;
use std::thread;

const STDIO_TRANSPORT: &str = "stdio";

pub(crate) fn run_stdio() -> anyhow::Result<()> {
    let runtime = Arc::new(ServiceRuntime::load().map_err(|_| {
        anyhow::anyhow!("application service startup failed: configuration unavailable")
    })?);
    let coordinator = ServiceCoordinator::new(
        runtime,
        ServiceTransportCapabilities::new(vec![STDIO_TRANSPORT.to_string()]),
    );
    let reader = BufReader::new(io::stdin());
    let writer = BufWriter::new(io::stdout());
    run_stdio_with_io(reader, writer, coordinator)
        .map(|_| ())
        .map_err(|_| anyhow::anyhow!("application service I/O failed"))
}

/// Run the service with an owned reader and writer.
///
/// The input reader is isolated on one bounded worker so the coordinator can write streamed turn
/// events while stdin is waiting for another request. On an I/O failure the reader is deliberately
/// detached: a blocking OS read cannot be interrupted portably, while the process is already on its
/// way out and active turns have been cancelled and drained first.
fn run_stdio_with_io<R: BufRead + Send + 'static, W: Write>(
    reader: R,
    writer: W,
    mut coordinator: ServiceCoordinator,
) -> io::Result<W> {
    let (input_sender, input_receiver) = bounded(super::turns::INPUT_QUEUE_CAPACITY);
    let reader_handle = thread::Builder::new()
        .name("magi-service-stdin".to_string())
        .spawn(move || feed_input(reader, input_sender))?;

    let mut writer = writer;
    let result = run_service_loop(&mut writer, &mut coordinator, input_receiver);
    if result.is_ok() {
        if reader_handle.join().is_err() {
            return Err(io::Error::other("service input reader panicked"));
        }
    } else {
        // See the function comment above. Dropping the handle detaches a reader that may be inside
        // a blocking stdin read; no service worker is left running by this path.
        drop(reader_handle);
    }
    result.map(|()| writer)
}

fn feed_input<R: BufRead>(mut reader: R, sender: Sender<InputRecord>) {
    loop {
        let record = match read_record(&mut reader, protocol::MAX_RECORD_BYTES) {
            Ok(record) => record,
            Err(_) => InputRecord::ReadError,
        };
        let done = matches!(record, InputRecord::Eof | InputRecord::ReadError);
        if sender.send(record).is_err() || done {
            return;
        }
    }
}

fn run_service_loop<W: Write>(
    writer: &mut W,
    coordinator: &mut ServiceCoordinator,
    input_receiver: Receiver<InputRecord>,
) -> io::Result<()> {
    loop {
        crossbeam_channel::select! {
            recv(input_receiver) -> record => {
                let record = match record {
                    Ok(record) => record,
                    Err(_) => {
                        return shutdown_active(
                            writer,
                            coordinator,
                            Some(io::Error::other("service input channel closed")),
                        );
                    }
                };
                match record {
                    InputRecord::Eof => return shutdown_active(writer, coordinator, None),
                    InputRecord::ReadError => {
                        return shutdown_active(
                            writer,
                            coordinator,
                            Some(io::Error::other("service input failed")),
                        );
                    }
                    InputRecord::Oversized => {
                        let outbound = coordinator.error_outbound(
                            protocol::RequestIdentity::default(),
                            protocol::ServiceErrorCode::RecordTooLarge,
                        );
                        if let Err(error) = write_messages(writer, outbound) {
                            return shutdown_active(writer, coordinator, Some(error));
                        }
                    }
                    InputRecord::Data(mut bytes) => {
                        strip_line_ending(&mut bytes);
                        let outbound = match protocol::decode_request(&bytes) {
                            Ok(request) => coordinator.dispatch_request(request),
                            Err(error) => coordinator.error_outbound(error.identity, error.code),
                        };
                        if let Err(error) = write_messages(writer, outbound) {
                            return shutdown_active(writer, coordinator, Some(error));
                        }
                    }
                }
            }
            recv(coordinator.worker_receiver()) -> message => {
                let message = match message {
                    Ok(message) => message,
                    Err(_) => {
                        return shutdown_active(
                            writer,
                            coordinator,
                            Some(io::Error::other("service turn channel closed")),
                        );
                    }
                };
                if let Err(error) = write_worker_message(writer, coordinator, message) {
                    return shutdown_active(writer, coordinator, Some(error));
                }
            }
        }
    }
}

fn write_worker_message<W: Write>(
    writer: &mut W,
    coordinator: &mut ServiceCoordinator,
    message: TurnWorkerMessage,
) -> io::Result<()> {
    let Some(ServiceWorkerOutput {
        outbound,
        terminal_turn_id,
    }) = coordinator.worker_output(message)
    else {
        return Ok(());
    };
    let result = write_messages(writer, outbound);
    if let Some(turn_id) = terminal_turn_id {
        // The coordinator marks a turn terminal before output. Releasing it after the write keeps
        // the request ID and session reservation through the terminal event.
        coordinator.finish_worker_output(&turn_id);
    }
    result
}

fn shutdown_active<W: Write>(
    writer: &mut W,
    coordinator: &mut ServiceCoordinator,
    mut first_error: Option<io::Error>,
) -> io::Result<()> {
    loop {
        let output = match coordinator.shutdown_next() {
            Ok(Some(output)) => output,
            Ok(None) => break,
            Err(_) => {
                if first_error.is_none() {
                    first_error = Some(io::Error::other("service turn channel closed"));
                }
                break;
            }
        };
        let ServiceWorkerOutput {
            outbound,
            terminal_turn_id,
        } = output;
        if first_error.is_none()
            && let Err(error) = write_messages(writer, outbound)
        {
            first_error = Some(error);
            coordinator.cancel_all();
        }
        if let Some(turn_id) = terminal_turn_id {
            coordinator.finish_worker_output(&turn_id);
        }
    }
    coordinator.join_all();
    match first_error {
        Some(error) => Err(error),
        None => writer.flush(),
    }
}

/// Write a complete outbound batch in order. The batch owns any request ID reservation until all
/// messages are encoded, written, and flushed; this keeps a correlated ID in flight through its
/// terminal event.
fn write_messages<W: Write>(writer: &mut W, outbound: ServiceOutbound) -> io::Result<()> {
    // Encode the whole batch before writing any of it. An invalid or oversized later message must
    // not leave a partial batch that could be mistaken for a complete correlated response.
    let encoded_messages = outbound
        .messages()
        .iter()
        .map(protocol::encode_message)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                protocol::ServiceErrorCode::InternalError.message(),
            )
        })?;

    for encoded in encoded_messages {
        writer.write_all(&encoded)?;
    }
    writer.flush()?;
    drop(outbound);
    Ok(())
}

enum InputRecord {
    Eof,
    Data(Vec<u8>),
    Oversized,
    ReadError,
}

fn read_record<R: BufRead>(reader: &mut R, max_bytes: usize) -> io::Result<InputRecord> {
    let mut bytes = Vec::with_capacity(max_bytes.min(4096));
    loop {
        let available = reader.fill_buf()?;
        if available.is_empty() {
            return if bytes.is_empty() {
                Ok(InputRecord::Eof)
            } else {
                Ok(InputRecord::Data(bytes))
            };
        }
        let take = available
            .iter()
            .position(|byte| *byte == b'\n')
            .map_or(available.len(), |index| index + 1);
        let ends_record = available[..take].last() == Some(&b'\n');
        if bytes
            .len()
            .checked_add(take)
            .is_none_or(|length| length > max_bytes)
        {
            reader.consume(take);
            if !ends_record {
                discard_record(reader)?;
            }
            return Ok(InputRecord::Oversized);
        }
        bytes.extend_from_slice(&available[..take]);
        reader.consume(take);
        if ends_record {
            return Ok(InputRecord::Data(bytes));
        }
    }
}

fn discard_record<R: BufRead>(reader: &mut R) -> io::Result<()> {
    loop {
        let available = reader.fill_buf()?;
        if available.is_empty() {
            return Ok(());
        }
        let take = available
            .iter()
            .position(|byte| *byte == b'\n')
            .map_or(available.len(), |index| index + 1);
        let ends_record = available[..take].last() == Some(&b'\n');
        reader.consume(take);
        if ends_record {
            return Ok(());
        }
    }
}

fn strip_line_ending(bytes: &mut Vec<u8>) {
    if bytes.last() == Some(&b'\n') {
        bytes.pop();
    }
    if bytes.last() == Some(&b'\r') {
        bytes.pop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        config::{
            Auth, AuthProviderRecord, EffectiveConfig, McPaths, ProviderCredential, Settings,
            write_auth,
        },
        thinking::ThinkingLevel,
    };
    use serde_json::{Value, json};
    use std::{collections::BTreeMap, io::Cursor};
    use tempfile::TempDir;
    fn runtime(temp: &TempDir) -> Arc<ServiceRuntime> {
        let paths = McPaths::from_root(temp.path().join("mc"));
        Arc::new(ServiceRuntime {
            config: EffectiveConfig {
                provider: Some("test".to_string()),
                model: Some("test-model".to_string()),
                no_color: true,
                file_autocomplete_respects_gitignore: true,
                custom_providers: BTreeMap::new(),
                thinking_level: ThinkingLevel::Default,
                api_key: None,
                auth: Some(ProviderCredential::NoAuth),
                paths: paths.clone(),
            },
            settings: Settings::default(),
            instructions: Vec::new(),
            skills: crate::skills::SkillDiscovery::default(),
            session_manager: crate::sessions::SessionManager::new(paths.sessions),
            cwd: temp.path().to_path_buf(),
            mcp: None,
        })
    }

    fn codex_runtime(temp: &TempDir) -> Arc<ServiceRuntime> {
        let paths = McPaths::from_root(temp.path().join("mc"));
        Arc::new(ServiceRuntime {
            config: EffectiveConfig {
                provider: Some(crate::providers::OPENAI_CODEX_PROVIDER.to_string()),
                model: Some("test-model".to_string()),
                no_color: true,
                file_autocomplete_respects_gitignore: true,
                custom_providers: BTreeMap::new(),
                thinking_level: ThinkingLevel::Default,
                api_key: None,
                // A cached startup credential must not override current-store status.
                auth: Some(ProviderCredential::OAuth {
                    access: "cached-access".to_string(),
                    account_id: Some("cached-account".to_string()),
                }),
                paths: paths.clone(),
            },
            settings: Settings::default(),
            instructions: Vec::new(),
            skills: crate::skills::SkillDiscovery::default(),
            session_manager: crate::sessions::SessionManager::new(paths.sessions),
            cwd: temp.path().to_path_buf(),
            mcp: None,
        })
    }

    fn dispatch_value(
        coordinator: &mut ServiceCoordinator,
        id: &str,
        method: &str,
        payload: Value,
        session_id: Option<&str>,
    ) -> Value {
        let mut request = protocol::ServiceRequest::new(id, method, payload);
        request.session_id = session_id.map(str::to_string);
        let outbound = coordinator.dispatch_request(request);
        serde_json::to_value(outbound.messages().first().unwrap()).unwrap()
    }

    fn assert_status(value: &Value, id: &str, session_id: &str, ready: bool) {
        assert_eq!(value["protocol_version"], protocol::PROTOCOL_VERSION);
        assert_eq!(value["kind"], "response");
        assert_eq!(value["request_id"], id);
        assert_eq!(value["session_id"], session_id);
        assert_eq!(value["method"], "status");
        assert_eq!(value["payload"]["service"], "ready");
        assert_eq!(value["payload"]["provider_auth_ready"], ready);
        assert!(value["payload"].get("provider").is_none());
        assert!(value["payload"].get("model").is_none());
        assert!(value["error"].is_null());
    }

    fn coordinator(temp: &TempDir) -> ServiceCoordinator {
        ServiceCoordinator::new(
            runtime(temp),
            ServiceTransportCapabilities::new(vec![STDIO_TRANSPORT.to_string()]),
        )
    }

    fn request(id: &str, method: &str, payload: Value) -> String {
        serde_json::json!({
            "protocol_version": protocol::PROTOCOL_VERSION,
            "kind": "request",
            "request_id": id,
            "method": method,
            "payload": payload,
        })
        .to_string()
    }

    fn error_message(id: &str, code: protocol::ServiceErrorCode) -> protocol::ServiceMessage {
        protocol::ServiceMessage::response(protocol::ServiceResponse::error(
            protocol::RequestIdentity {
                request_id: Some(id.to_string()),
                ..protocol::RequestIdentity::default()
            },
            code,
        ))
    }

    fn event_message(id: &str, event: &str, payload: Value) -> protocol::ServiceMessage {
        protocol::ServiceMessage::Event(protocol::ServiceEvent {
            protocol_version: protocol::PROTOCOL_VERSION,
            kind: protocol::MessageKind::Event,
            event_id: format!("{event}-1"),
            request_id: id.to_string(),
            session_id: None,
            event: event.to_string(),
            payload,
        })
    }

    struct GuardCheckingWriter<'a> {
        dispatcher: &'a ServiceDispatcher,
        request_id: &'static str,
        output: Vec<u8>,
        checked_write: bool,
        checked_flush: bool,
    }

    impl std::io::Write for GuardCheckingWriter<'_> {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            assert!(matches!(
                self.dispatcher.begin_request(self.request_id),
                Err(protocol::ServiceErrorCode::DuplicateRequestId)
            ));
            self.checked_write = true;
            self.output.extend_from_slice(bytes);
            Ok(bytes.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            assert!(matches!(
                self.dispatcher.begin_request(self.request_id),
                Err(protocol::ServiceErrorCode::DuplicateRequestId)
            ));
            self.checked_flush = true;
            Ok(())
        }
    }

    #[test]
    fn bounded_reader_resynchronizes_after_an_oversized_record() {
        let mut input = vec![b'x'; protocol::MAX_RECORD_BYTES + 1];
        input.push(b'\n');
        input.extend_from_slice(
            request(
                "ok",
                "initialize",
                json!({
                    "supported_protocol_versions": [1]
                }),
            )
            .as_bytes(),
        );
        input.push(b'\n');
        let mut reader = Cursor::new(input);

        assert!(matches!(
            read_record(&mut reader, protocol::MAX_RECORD_BYTES).unwrap(),
            InputRecord::Oversized
        ));
        let InputRecord::Data(bytes) =
            read_record(&mut reader, protocol::MAX_RECORD_BYTES).unwrap()
        else {
            panic!("expected the bounded reader to continue after the oversized record");
        };
        let value: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(value["request_id"], "ok");
    }

    #[test]
    fn stdio_loop_handles_crlf_and_final_unterminated_record() {
        let temp = TempDir::new().unwrap();
        let mut input = request(
            "init",
            "initialize",
            json!({
                "supported_protocol_versions": [1]
            }),
        );
        input.push_str("\r\nnot-json\r\n");
        input.push_str(&request("status", "status", json!({})));

        let output = run_stdio_with_io(
            Cursor::new(input.into_bytes()),
            Vec::new(),
            coordinator(&temp),
        )
        .unwrap();

        let lines = String::from_utf8(output)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).unwrap())
            .collect::<Vec<_>>();
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0]["request_id"], "init");
        assert_eq!(lines[1]["error"]["code"], "invalid_json");
        assert_eq!(lines[2]["request_id"], "status");
        assert_eq!(lines[2]["payload"]["provider_auth_ready"], false);
    }

    #[test]
    fn service_status_reads_current_auth_for_one_long_lived_runtime() {
        let temp = TempDir::new().unwrap();
        let runtime = codex_runtime(&temp);
        let paths = runtime.config.paths.clone();
        let mut coordinator = ServiceCoordinator::new(
            runtime,
            ServiceTransportCapabilities::new(vec![STDIO_TRANSPORT.to_string()]),
        );

        let initialize = dispatch_value(
            &mut coordinator,
            "init-1",
            "initialize",
            json!({"supported_protocol_versions": [1]}),
            None,
        );
        assert!(initialize["error"].is_null());

        let missing = dispatch_value(
            &mut coordinator,
            "status-missing",
            "status",
            json!({}),
            Some("session-1"),
        );
        assert_status(&missing, "status-missing", "session-1", false);

        let mut auth = Auth::default();
        auth.providers.insert(
            crate::providers::OPENAI_CODEX_PROVIDER.to_string(),
            AuthProviderRecord::OAuth {
                access: "access".to_string(),
                refresh: Some("refresh".to_string()),
                expires: Some(chrono::Utc::now().timestamp() + 3_600),
                account_id: Some("account".to_string()),
            },
        );
        write_auth(&paths, &auth).unwrap();
        let ready = dispatch_value(
            &mut coordinator,
            "status-ready",
            "status",
            json!({}),
            Some("session-1"),
        );
        assert_status(&ready, "status-ready", "session-1", true);

        auth.providers.insert(
            crate::providers::OPENAI_CODEX_PROVIDER.to_string(),
            AuthProviderRecord::OAuth {
                access: String::new(),
                refresh: Some("refresh".to_string()),
                expires: Some(1),
                account_id: None,
            },
        );
        write_auth(&paths, &auth).unwrap();
        let refreshable_auth_bytes = std::fs::read(&paths.auth_file).unwrap();
        let refreshable = dispatch_value(
            &mut coordinator,
            "status-refreshable",
            "status",
            json!({}),
            Some("session-1"),
        );
        assert_status(&refreshable, "status-refreshable", "session-1", true);
        assert_eq!(
            std::fs::read(&paths.auth_file).unwrap(),
            refreshable_auth_bytes
        );

        write_auth(&paths, &Auth::default()).unwrap();
        let removed = dispatch_value(
            &mut coordinator,
            "status-removed",
            "status",
            json!({}),
            Some("session-1"),
        );
        assert_status(&removed, "status-removed", "session-1", false);
    }

    #[test]
    fn service_status_sanitizes_shared_auth_read_failures_and_keeps_correlation() {
        let temp = TempDir::new().unwrap();
        let runtime = codex_runtime(&temp);
        let paths = runtime.config.paths.clone();
        let mut coordinator = ServiceCoordinator::new(
            runtime,
            ServiceTransportCapabilities::new(vec![STDIO_TRANSPORT.to_string()]),
        );
        let initialize = dispatch_value(
            &mut coordinator,
            "init-1",
            "initialize",
            json!({"supported_protocol_versions": [1]}),
            None,
        );
        assert!(initialize["error"].is_null());

        write_auth(&paths, &Auth::default()).unwrap();
        std::fs::write(&paths.auth_file, b"{\"malformed\":\"raw-auth-data\"").unwrap();
        let failure = dispatch_value(
            &mut coordinator,
            "status-read-failure",
            "status",
            json!({}),
            Some("session-1"),
        );

        assert_eq!(failure["protocol_version"], protocol::PROTOCOL_VERSION);
        assert_eq!(failure["kind"], "response");
        assert_eq!(failure["request_id"], "status-read-failure");
        assert_eq!(failure["session_id"], "session-1");
        assert_eq!(failure["method"], "status");
        assert!(failure["payload"].is_null());
        assert_eq!(failure["error"]["code"], "internal_error");
        assert_eq!(
            failure["error"]["message"],
            protocol::ServiceErrorCode::InternalError.message()
        );
        let encoded = failure.to_string();
        assert!(!encoded.contains("raw-auth-data"));
        assert!(!encoded.contains(&paths.auth_file.to_string_lossy().to_string()));
        assert!(!encoded.contains(crate::providers::OPENAI_CODEX_PROVIDER));
    }

    #[test]
    fn outbound_writer_preserves_every_message_in_order() {
        let mut output = Vec::new();
        write_messages(
            &mut output,
            ServiceOutbound::unguarded(vec![
                error_message("first", protocol::ServiceErrorCode::InvalidJson),
                error_message("second", protocol::ServiceErrorCode::InvalidPayload),
            ]),
        )
        .unwrap();

        let lines = String::from_utf8(output)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).unwrap())
            .collect::<Vec<_>>();
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0]["request_id"], "first");
        assert_eq!(lines[0]["error"]["code"], "invalid_json");
        assert_eq!(lines[1]["request_id"], "second");
        assert_eq!(lines[1]["error"]["code"], "invalid_payload");
    }

    #[test]
    fn outbound_batch_keeps_request_id_reserved_through_terminal_event_write() {
        let dispatcher = ServiceDispatcher::new(
            ServiceSnapshot::new(|| Ok(false)),
            ServiceTransportCapabilities::new(vec![STDIO_TRANSPORT.to_string()]),
        );
        let guard = dispatcher.begin_request("stream-1").unwrap();
        let outbound = ServiceOutbound::guarded(
            vec![
                error_message("stream-1", protocol::ServiceErrorCode::InvalidJson),
                event_message("stream-1", "terminal", json!({"done": true})),
            ],
            guard,
        );
        let mut writer = GuardCheckingWriter {
            dispatcher: &dispatcher,
            request_id: "stream-1",
            output: Vec::new(),
            checked_write: false,
            checked_flush: false,
        };

        write_messages(&mut writer, outbound).unwrap();

        assert!(writer.checked_write);
        assert!(writer.checked_flush);
        let lines = String::from_utf8(writer.output)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).unwrap())
            .collect::<Vec<_>>();
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0]["kind"], "response");
        assert_eq!(lines[1]["kind"], "event");
        assert!(lines.iter().all(|line| line["request_id"] == "stream-1"));
        assert!(dispatcher.begin_request("stream-1").is_ok());
    }

    #[test]
    fn oversized_correlated_response_fails_without_uncorrelated_fallback() {
        let mut response = protocol::ServiceResponse::error(
            protocol::RequestIdentity {
                request_id: Some("response-1".to_string()),
                session_id: Some("session-1".to_string()),
                method: Some("status".to_string()),
            },
            protocol::ServiceErrorCode::InvalidPayload,
        );
        response.error.as_mut().unwrap().message =
            "x".repeat(protocol::MAX_ERROR_MESSAGE_BYTES + 1);
        let mut output = Vec::new();

        let error = write_messages(
            &mut output,
            ServiceOutbound::unguarded(vec![protocol::ServiceMessage::response(response)]),
        )
        .unwrap_err();

        assert_eq!(error.kind(), std::io::ErrorKind::InvalidData);
        assert!(output.is_empty());
    }

    #[test]
    fn oversized_correlated_event_fails_before_writing_any_batch_message() {
        let text = "x".repeat(protocol::MAX_STRING_BYTES);
        let oversized_event = event_message(
            "event-request-1",
            "activity",
            json!({"values": [text.clone(), text.clone(), text]}),
        );
        let mut output = Vec::new();

        let error = write_messages(
            &mut output,
            ServiceOutbound::unguarded(vec![
                error_message("event-request-1", protocol::ServiceErrorCode::InvalidJson),
                oversized_event,
            ]),
        )
        .unwrap_err();

        assert_eq!(error.kind(), std::io::ErrorKind::InvalidData);
        assert!(output.is_empty());
    }
}
