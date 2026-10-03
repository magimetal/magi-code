use super::*;
use crate::{
    cancellation::AgentCancellation,
    config::{CliConfigOverrides, McPaths},
    runtime_context::{LaunchContext, StartupPolicy},
    sessions::{SessionEvent, SessionEventKind},
};

fn with_runtime(test: impl FnOnce(RuntimeContext)) {
    let env = crate::test_support::env::env_lock();
    let _home = env.save("HOME");
    let _provider = env.save("MC_PROVIDER");
    let _model = env.save("MC_MODEL");
    let temp = tempfile::tempdir().unwrap();
    env.set_var("HOME", temp.path());
    env.remove_var("MC_PROVIDER");
    env.remove_var("MC_MODEL");
    let cwd = temp.path().join("project");
    std::fs::create_dir(&cwd).unwrap();
    let paths =
        McPaths::from_root_and_project_dir(temp.path().join("home"), cwd.canonicalize().unwrap());
    paths.ensure_runtime_dirs().unwrap();
    std::fs::write(&paths.settings_file, serde_json::to_vec(&json!({
        "providers": {"custom": {"fixture": {"label": "Fixture", "base_url": "http://127.0.0.1:9/v1"}}},
        "agent": {"model": {"provider": "fixture", "model": "fixture-model"}},
    })).unwrap()).unwrap();
    let launch = LaunchContext::load(
        cwd.canonicalize().unwrap(),
        paths.clone(),
        CliConfigOverrides::default(),
    )
    .unwrap();
    let policy = StartupPolicy::load(
        &launch.settings,
        &launch.discovered_skills,
        &paths,
        &AgentCancellation::default(),
    )
    .unwrap();
    test(RuntimeContext {
        launch,
        policy,
        attachment: None,
    });
}
fn action(context: &mut RuntimeContext, action: Action) -> Result<Value, &'static str> {
    context.session_action(action, &AgentCancellation::default())
}
fn append(context: &RuntimeContext, kind: SessionEventKind, payload: Value) {
    let session = &context.attachment.as_ref().unwrap().session;
    session
        .append_with_outcome(&SessionEvent::new_kind(
            kind,
            session.id().to_owned(),
            context.launch.cwd.clone(),
            payload,
        ))
        .unwrap();
}
fn page(
    context: &mut RuntimeContext,
    attached: &Value,
    cursor: Option<String>,
) -> Result<Value, &'static str> {
    action(
        context,
        Action::Page {
            session_id: attached["session_id"].as_str().unwrap().into(),
            revision: attached["revision"].as_str().unwrap().into(),
            cursor,
        },
    )
}

#[test]
fn lazy_session_reuse_durable_append_restart_and_writer_lifetime() {
    with_runtime(|mut context| {
        let created = action(&mut context, Action::Create).unwrap();
        assert_eq!(created["durable"], false);
        let id = created["session_id"].as_str().unwrap().to_owned();
        assert!(!context.attachment.as_ref().unwrap().session.path().exists());
        let reopened = action(&mut context, Action::Open(id.clone())).unwrap();
        assert_eq!(reopened["durable"], false);
        assert_eq!(
            page(&mut context, &created, None).unwrap_err(),
            "stale_revision"
        );
        assert_eq!(
            page(&mut context, &reopened, None).unwrap()["complete"],
            true
        );
        let manager = SessionManager::new(context.launch.config.paths.sessions.clone());
        assert!(
            manager
                .open(&id)
                .unwrap()
                .try_frontend_writer()
                .unwrap()
                .is_none()
        );
        append(
            &context,
            SessionEventKind::UserInput,
            json!({"text":"durable input"}),
        );
        append(
            &context,
            SessionEventKind::AssistantChunk,
            json!({"text":"partial reply"}),
        );
        assert_eq!(
            page(&mut context, &reopened, None).unwrap_err(),
            "stale_revision"
        );
        let reopened = action(&mut context, Action::Open(id.clone())).unwrap();
        assert_eq!(reopened["durable"], true);
        let history = page(&mut context, &reopened, None).unwrap();
        assert_eq!(history["complete"], false);
        assert_eq!(history["entries"][1]["text"], "partial reply");
        assert_eq!(history["entries"][1]["partial"], true);
        let owner = context.attachment.take().unwrap();
        let worker_session = owner.session.clone();
        drop(owner);
        assert!(
            manager
                .open(&id)
                .unwrap()
                .try_frontend_writer()
                .unwrap()
                .is_none()
        );
        drop(worker_session);
        let restarted = action(&mut context, Action::Open(id.clone())).unwrap();
        assert_eq!(restarted["durable"], true);
        assert_eq!(
            page(&mut context, &restarted, None).unwrap()["entries"]
                .as_array()
                .unwrap()
                .len(),
            3
        );
        context.attachment = None;
        let lease = manager
            .open_existing(id)
            .unwrap()
            .admit_standalone_writer()
            .unwrap();
        drop(lease);
        let unpersisted = action(&mut context, Action::Create).unwrap();
        let lazy_id = unpersisted["session_id"].as_str().unwrap().to_owned();
        context.attachment = None;
        assert_eq!(
            action(&mut context, Action::Open(lazy_id)).unwrap_err(),
            "session_missing"
        );
        // Empty durable files can resume, but deletion must not fabricate durability.
        let empty = manager.open("empty-durable").unwrap();
        std::fs::write(empty.path(), "").unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(empty.path(), std::fs::Permissions::from_mode(0o600)).unwrap();
        let opened = action(&mut context, Action::Open(empty.id().into())).unwrap();
        assert_eq!(opened["durable"], true);
        std::fs::remove_file(empty.path()).unwrap();
        assert_eq!(
            page(&mut context, &opened, None).unwrap_err(),
            "stale_revision"
        );
        assert_eq!(
            action(&mut context, Action::Open(empty.id().into())).unwrap_err(),
            "session_missing"
        );
        assert_eq!(
            context.attachment.as_ref().unwrap().session.id(),
            empty.id()
        );
    });
}

#[test]
fn history_reconciles_tool_segments_completed_and_cancelled_replies_without_private_events() {
    with_runtime(|mut context| {
        action(&mut context, Action::Create).unwrap();
        let events = [
            (SessionEventKind::UserInput, json!({"text":"prompt"})),
            (SessionEventKind::AssistantChunk, json!({"text":"Read."})),
            (
                SessionEventKind::ToolCall,
                json!({"id":"call","name":"read","arguments":{}}),
            ),
            (
                SessionEventKind::ToolResult,
                json!({"call_id":"call","result":{"tool_name":"read","success":true,"content":"private tool body","metadata":{}}}),
            ),
            (
                SessionEventKind::ReasoningSummary,
                json!({"text":"permitted summary", "provider_summary":true}),
            ),
            (SessionEventKind::AssistantChunk, json!({"text":"Done."})),
            (
                SessionEventKind::ReasoningSummary,
                json!({"text":"unverified legacy reasoning"}),
            ),
            (
                SessionEventKind::ReasoningSummary,
                json!({"text":"unverified current reasoning", "provider_summary":false}),
            ),
            (
                SessionEventKind::AssistantOutput,
                json!({"text":"Read.Done."}),
            ),
            (
                SessionEventKind::UserInput,
                json!({"text":"automatic hidden prompt","origin":"automatic_compaction"}),
            ),
            (
                SessionEventKind::Compaction,
                json!({"summary":"bounded compaction"}),
            ),
            (SessionEventKind::UserInput, json!({"text":"cancel me"})),
            (SessionEventKind::AssistantChunk, json!({"text":"partial"})),
            (
                SessionEventKind::TurnStatus,
                json!({"status":"cancelled","assistant_text":"partial"}),
            ),
            (SessionEventKind::UserInput, json!({"text":"failed turn"})),
            (
                SessionEventKind::TurnStatus,
                json!({"status":"failed","assistant_text":"fallback reply","error_summary":"safe failure"}),
            ),
            (
                SessionEventKind::ProviderResponseItem,
                json!({"raw_reasoning":"private chain","encrypted_content":"private blob"}),
            ),
        ];
        for (kind, payload) in events {
            append(&context, kind, payload);
        }
        let id = context.attachment.as_ref().unwrap().session.id().to_owned();
        let attached = action(&mut context, Action::Open(id)).unwrap();
        let page = page(&mut context, &attached, None).unwrap();
        let entries = page["entries"].as_array().unwrap();
        let replies = entries
            .iter()
            .filter(|e| e["kind"] == "assistant")
            .map(|e| (e["text"].as_str().unwrap(), e["partial"].as_bool().unwrap()))
            .collect::<Vec<_>>();
        assert_eq!(
            replies,
            [
                ("Read.", false),
                ("Done.", false),
                ("partial", true),
                ("fallback reply", true)
            ]
        );
        for private in [
            "Read.Done.",
            "automatic hidden prompt",
            "private chain",
            "private blob",
            "private tool body",
            "unverified legacy reasoning",
            "unverified current reasoning",
        ] {
            assert!(!page.to_string().contains(private));
        }
        assert_eq!(page["complete"], true);
    });
}

#[test]
fn large_unicode_escaped_history_pages_are_ordered_bounded_and_revision_scoped() {
    with_runtime(|mut context| {
        action(&mut context, Action::Create).unwrap();
        let text = "🙂\n\t\"\\".repeat(20_000);
        append(&context, SessionEventKind::UserInput, json!({"text":text}));
        append(
            &context,
            SessionEventKind::AssistantOutput,
            json!({"text":"complete"}),
        );
        let id = context.attachment.as_ref().unwrap().session.id().to_owned();
        let attached = action(&mut context, Action::Open(id)).unwrap();
        let mut cursor = None;
        let mut parts = Vec::new();
        let mut pages = 0;
        loop {
            let result = page(&mut context, &attached, cursor.take()).unwrap();
            assert!(serde_json::to_vec(&result).unwrap().len() <= PAGE_BYTES);
            let entries = result["entries"].as_array().unwrap();
            assert!(entries.len() <= PAGE_ENTRIES);
            for entry in entries {
                assert!(entry["text"].as_str().unwrap().len() <= CHUNK_BYTES);
                if entry["kind"] == "user" {
                    parts.push(entry.clone());
                }
            }
            pages += 1;
            cursor = result["next_cursor"].as_str().map(str::to_owned);
            if cursor.is_none() {
                assert_eq!(result["complete"], true);
                break;
            }
            assert_eq!(result["complete"], false);
        }
        assert!(pages > 1);
        assert_eq!(
            parts
                .iter()
                .map(|e| e["text"].as_str().unwrap())
                .collect::<String>(),
            text
        );
        for (part, entry) in parts.iter().enumerate() {
            assert_eq!(entry["part"], part);
            assert_eq!(entry["message_id"], parts[0]["message_id"]);
            assert_eq!(entry["last_part"], part + 1 == parts.len());
        }
        assert_eq!(
            page(&mut context, &attached, Some("forged".into())).unwrap_err(),
            "stale_revision"
        );
        append(&context, SessionEventKind::UserInput, json!({"text":"new"}));
        assert_eq!(
            page(&mut context, &attached, None).unwrap_err(),
            "stale_revision"
        );
    });
}

#[test]
fn invalid_busy_wrong_workspace_and_over_budget_opens_preserve_previous_attachment() {
    with_runtime(|mut context| {
        let previous = action(&mut context, Action::Create).unwrap();
        let manager = SessionManager::new(context.launch.config.paths.sessions.clone());
        assert_eq!(
            action(&mut context, Action::Open("missing".into())).unwrap_err(),
            "session_missing"
        );
        for (name, kind, payload, expected) in [
            (
                "wrong-cwd",
                SessionEventKind::UserInput,
                json!({"text":"wrong"}),
                "cwd_mismatch",
            ),
            (
                "limit",
                SessionEventKind::AssistantOutput,
                json!({"text":"x".repeat(chat::CHAT_MAX_BYTES+1)}),
                "history_limit",
            ),
            (
                "scope",
                SessionEventKind::UserInput,
                json!({"text":"scope", "task_scope_version":1}),
                "session_invalid",
            ),
        ] {
            let session = manager.open(name).unwrap();
            let cwd = if name == "wrong-cwd" {
                context.launch.config.paths.root.clone()
            } else {
                context.launch.cwd.clone()
            };
            session
                .append_with_outcome(&SessionEvent::new_kind(kind, name.into(), cwd, payload))
                .unwrap();
            assert_eq!(
                action(&mut context, Action::Open(name.into())).unwrap_err(),
                expected
            );
            assert!(
                session.try_frontend_writer().unwrap().is_some(),
                "failed admission leaked owner"
            );
        }
        let busy = manager.create().unwrap().admit_standalone_writer().unwrap();
        busy.append_with_outcome(&SessionEvent::new_kind(
            SessionEventKind::UserInput,
            busy.id().into(),
            context.launch.cwd.clone(),
            json!({"text":"busy"}),
        ))
        .unwrap();
        assert_eq!(
            action(&mut context, Action::Open(busy.id().into())).unwrap_err(),
            "session_busy"
        );
        let malformed = manager.open("malformed").unwrap();
        std::fs::write(malformed.path(), "not json\n").unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(malformed.path(), std::fs::Permissions::from_mode(0o600)).unwrap();
        assert_eq!(
            action(&mut context, Action::Open("malformed".into())).unwrap_err(),
            "session_invalid"
        );
        let symlink = manager.open("symlink").unwrap();
        std::os::unix::fs::symlink(malformed.path(), symlink.path()).unwrap();
        assert_eq!(
            action(&mut context, Action::Open("symlink".into())).unwrap_err(),
            "session_invalid"
        );
        let oversize = manager.open("oversize").unwrap();
        let file = std::fs::File::create(oversize.path()).unwrap();
        file.set_permissions(std::fs::Permissions::from_mode(0o600))
            .unwrap();
        file.set_len((crate::context::REPLAY_JSONL_MAX_BYTES + 1) as u64)
            .unwrap();
        assert_eq!(
            action(&mut context, Action::Open("oversize".into())).unwrap_err(),
            "history_limit"
        );
        for (id, kind) in [
            ("bad-user", SessionEventKind::UserInput),
            ("bad-assistant", SessionEventKind::AssistantOutput),
            ("bad-summary", SessionEventKind::ReasoningSummary),
        ] {
            let malformed_payload = manager.open(id).unwrap();
            malformed_payload
                .append_with_outcome(&SessionEvent::new_kind(
                    kind,
                    id.into(),
                    context.launch.cwd.clone(),
                    json!({"text":3}),
                ))
                .unwrap();
            assert_eq!(
                action(&mut context, Action::Open(id.into())).unwrap_err(),
                "session_invalid"
            );
        }
        assert_eq!(
            context.attachment.as_ref().unwrap().session.id(),
            previous["session_id"]
        );
    });
}

#[test]
fn resume_restores_preferences_and_delegated_ceiling_after_compaction_without_reloading_settings() {
    with_runtime(|mut context| {
        action(&mut context, Action::Create).unwrap();
        let paths = context.launch.config.paths.clone();
        crate::model_catalog::write_catalog_cache_for_configured_provider(
            &paths,
            "fixture",
            &[crate::model_catalog::ModelCatalogEntry::new(
                "fixture",
                "saved-model",
            )],
        )
        .unwrap();
        let tools = crate::tools::ToolRuntime::new_with_full_settings_and_mcp(
            context.launch.cwd.clone(),
            paths.clone(),
            context.launch.settings.clone(),
            None,
        )
        .unwrap();
        let task: crate::subagents::SubagentTask = serde_json::from_value(json!({
            "intent":"inspect only", "mode":"inspect", "agent":null,"context":null,"cwd":null
        }))
        .unwrap();
        let scope = crate::sessions::task_scope::TaskScope::new(&task, &tools).unwrap();
        append(
            &context,
            SessionEventKind::TaskScope,
            serde_json::to_value(scope).unwrap(),
        );
        append(
            &context,
            SessionEventKind::SessionPreferences,
            json!({
                "provider":"fixture", "model":"saved-model", "requested_thinking":"high"
            }),
        );
        append(
            &context,
            SessionEventKind::UserInput,
            json!({"text":"inspect only", "task_scope_version":1}),
        );
        append(
            &context,
            SessionEventKind::AssistantOutput,
            json!({"text":"findings"}),
        );
        let session = context.attachment.as_ref().unwrap().session.clone();
        let snapshot = session.prepare_compaction_snapshot().unwrap();
        crate::sessions::record_session_compaction_at_byte_offset_with_snapshot(
            &session,
            &context.launch.cwd,
            "inspection summary",
            "fixture",
            "saved-model",
            session.history_bytes().unwrap(),
            snapshot,
        )
        .unwrap();
        let before = std::fs::read(session.path()).unwrap();
        let id = session.id().to_owned();
        let path = session.path().to_path_buf();
        drop(session);
        // External changes cannot erase admitted custom-provider configuration or disable selection.
        std::fs::write(&paths.settings_file, "{}").unwrap();
        context.attachment = None;
        let attached = action(&mut context, Action::Open(id.clone())).unwrap();
        assert_eq!(
            context.effective_config().model.as_deref(),
            Some("saved-model")
        );
        assert_eq!(
            context.effective_config().thinking_level,
            crate::thinking::ThinkingLevel::High
        );
        assert!(
            !attached["notices"]
                .as_array()
                .unwrap()
                .iter()
                .any(|n| n == "saved_selection_unavailable")
        );
        let mut resumed_tools = tools.clone();
        context
            .attachment
            .as_ref()
            .unwrap()
            .task_scope
            .as_ref()
            .unwrap()
            .apply(&mut resumed_tools)
            .unwrap();
        assert!(
            !resumed_tools
                .dispatch("write", json!({"path":"promoted.txt","content":"denied"}))
                .success
        );
        assert!(
            !resumed_tools
                .for_code_mode()
                .dispatch("write", json!({"path":"promoted.txt","content":"denied"}))
                .success
        );
        assert_eq!(std::fs::read(&path).unwrap(), before);
        let history = page(&mut context, &attached, None).unwrap();
        assert_eq!(history["entries"][0]["kind"], "compaction");
        assert_eq!(history["entries"][0]["text"], "inspection summary");
        append(
            &context,
            SessionEventKind::SessionPreferences,
            json!({
                "provider":"fixture", "model":"not-in-cache", "requested_thinking":"low"
            }),
        );
        let attached = action(&mut context, Action::Open(id)).unwrap();
        assert_eq!(
            context.effective_config().model.as_deref(),
            Some("fixture-model")
        );
        assert_eq!(
            context.effective_config().thinking_level,
            crate::thinking::ThinkingLevel::Low
        );
        assert!(
            attached["notices"]
                .as_array()
                .unwrap()
                .iter()
                .any(|n| n == "saved_selection_unavailable")
        );
        assert_eq!(std::fs::read(&paths.settings_file).unwrap(), b"{}");
    });
}

#[test]
fn legacy_cwd_notice_and_joined_chunk_redaction_do_not_fabricate_verification() {
    with_runtime(|mut context| {
        let manager = SessionManager::new(context.launch.config.paths.sessions.clone());
        let session = manager.open("legacy").unwrap();
        session
            .append_with_outcome(&SessionEvent::new_kind(
                SessionEventKind::UserInput,
                "legacy".into(),
                std::path::PathBuf::new(),
                json!({"text":"legacy"}),
            ))
            .unwrap();
        let mut legacy: Value =
            serde_json::from_slice(&std::fs::read(session.path()).unwrap()).unwrap();
        legacy.as_object_mut().unwrap().remove("cwd");
        std::fs::write(
            session.path(),
            serde_json::to_string(&legacy).unwrap() + "\n",
        )
        .unwrap();
        let attached = action(&mut context, Action::Open("legacy".into())).unwrap();
        assert_eq!(attached["notices"], json!(["cwd_unverified"]));
        // Raw legacy fixture: secrets split between stored deltas must redact after joining.
        let secret = "sk-proj-abcdefghijklmnopqrstuvwxyz0123456789";
        for text in [&secret[..10], &secret[10..]] {
            session
                .append_with_outcome(&SessionEvent::new_kind(
                    SessionEventKind::AssistantChunk,
                    "legacy".into(),
                    std::path::PathBuf::new(),
                    json!({"text":text}),
                ))
                .unwrap();
        }
        let attached = action(&mut context, Action::Open("legacy".into())).unwrap();
        let history = page(&mut context, &attached, None).unwrap();
        assert!(!history.to_string().contains(secret));
        assert_eq!(history["complete"], false);
    });
}

#[test]
fn writer_lease_survives_mcp_cleanup_until_runtime_owner_finishes() {
    with_runtime(|mut context| {
        use std::io::{BufRead, Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/mcp", listener.local_addr().unwrap());
        let (started, seen_delete) = std::sync::mpsc::sync_channel(1);
        let (release, released) = std::sync::mpsc::sync_channel(1);
        let server = std::thread::spawn(move || {
            for connection in listener.incoming() {
                let mut stream = connection.unwrap();
                stream
                    .set_read_timeout(Some(std::time::Duration::from_secs(5)))
                    .unwrap();
                let mut reader = std::io::BufReader::new(&mut stream);
                let mut head = String::new();
                let mut length = 0;
                loop {
                    let mut line = String::new();
                    reader.read_line(&mut line).unwrap();
                    if line == "\r\n" {
                        break;
                    }
                    if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                        length = value.trim().parse::<usize>().unwrap();
                    }
                    head.push_str(&line);
                }
                let mut body = vec![0; length];
                reader.read_exact(&mut body).unwrap();
                drop(reader);
                if head.starts_with("DELETE ") {
                    started.send(()).unwrap();
                    released
                        .recv_timeout(std::time::Duration::from_secs(5))
                        .unwrap();
                    stream.write_all(b"HTTP/1.1 204 No Content\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
                    break;
                }
                if head.starts_with("GET ") {
                    stream.write_all(b"HTTP/1.1 405 Method Not Allowed\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
                    continue;
                }
                let request: Value = serde_json::from_slice(&body).unwrap();
                if request["method"] == "notifications/initialized" {
                    stream.write_all(b"HTTP/1.1 204 No Content\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
                    continue;
                }
                let result = if request["method"] == "initialize" {
                    json!({"protocolVersion":"2025-03-26","capabilities":{},"serverInfo":{"name":"fixture","version":"1"}})
                } else {
                    json!({"tools":[]})
                };
                let reply = json!({"jsonrpc":"2.0","id":request["id"],"result":result}).to_string();
                write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nMcp-Session-Id: owned\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", reply.len(), reply).unwrap();
            }
        });
        let settings = crate::config::McpServersSettings::from([(
            "fixture".into(),
            crate::config::McpServerConfig::Http(crate::config::McpHttpServerConfig {
                url,
                headers: Default::default(),
                oauth: None,
                enabled: true,
                timeout: Some(5),
            }),
        )]);
        let manager =
            crate::mcp::manager::McpManager::from_settings_strict(&settings, None).unwrap();
        context.policy.mcp = Some(Arc::new(Mutex::new(manager)));
        let attached = action(&mut context, Action::Create).unwrap();
        let contender = SessionManager::new(context.launch.config.paths.sessions.clone())
            .open(attached["session_id"].as_str().unwrap())
            .unwrap();
        let cleanup = std::thread::spawn(move || drop(context));
        seen_delete
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap();
        let held = contender.try_frontend_writer().unwrap().is_none();
        release.send(()).unwrap();
        cleanup.join().unwrap();
        server.join().unwrap();
        assert!(held, "writer released before backend cleanup finished");
        assert!(contender.try_frontend_writer().unwrap().is_some());
    });
}

#[test]
fn history_preserves_summary_order_identity_and_reconciles_split_secrets() {
    with_runtime(|mut context| {
        action(&mut context, Action::Create).unwrap();
        let session = &context.attachment.as_ref().unwrap().session;
        let id = session.id().to_owned();
        let secret = "sk-proj-abcdefghijklmnopqrstuvwxyz0123456789";
        // Legacy records bypass append redaction to exercise presentation redaction.
        let events = [
            ("user_input", json!({"text":"prompt"})),
            ("assistant_chunk", json!({"text":&secret[..10]})),
            ("assistant_chunk", json!({"text":&secret[10..]})),
            (
                "reasoning_summary",
                json!({"item_id":"summary", "turn_id":"1", "text":"old summary", "provider_summary":true}),
            ),
            (
                "reasoning_summary",
                json!({"item_id":"summary", "turn_id":"1", "text":"permitted summary", "provider_summary":true}),
            ),
            ("assistant_chunk", json!({"text":"after summary"})),
            (
                "assistant_output",
                json!({"text":format!("{secret}after summary")}),
            ),
            (
                "tool_call",
                json!({"id":"call", "name":"read", "arguments":{}}),
            ),
            (
                "tool_display_result",
                json!({"call_id":"call", "result":{"tool_name":"read", "success":true,"content":"private body","metadata":{}}}),
            ),
            ("turn_status", json!({"status":"complete"})),
        ];
        let bytes = events
            .into_iter()
            .map(|(kind, payload)| {
                serde_json::to_string(&SessionEvent::new(
                    kind,
                    id.clone(),
                    context.launch.cwd.clone(),
                    payload,
                ))
                .unwrap()
                    + "\n"
            })
            .collect::<String>();
        std::fs::write(session.path(), bytes).unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(session.path(), std::fs::Permissions::from_mode(0o600)).unwrap();
        let opened = action(&mut context, Action::Open(id)).unwrap();
        let history = page(&mut context, &opened, None).unwrap();
        let entries = history["entries"].as_array().unwrap();
        assert_eq!(entries.len(), 5);
        assert_eq!(entries[1]["kind"], "assistant");
        assert!(!entries[1]["text"].as_str().unwrap().contains(secret));
        assert_eq!(entries[2]["text"], "permitted summary");
        assert_eq!(entries[3]["text"], "after summary");
        assert_eq!(entries[4]["partial"], false);
        assert_eq!(history["complete"], true);
        assert!(!history.to_string().contains("private body"));
    });
}
