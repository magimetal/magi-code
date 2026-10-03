use super::*;
use crate::output::{ActivityEvent, OutputEvent};
use crossbeam_channel::bounded;

#[test]
fn apply_footer_context_does_not_read_git_branch() {
    let temp = tempfile::TempDir::new().unwrap();
    let git_dir = temp.path().join(".git");
    fs::create_dir(&git_dir).unwrap();
    fs::write(git_dir.join("HEAD"), "ref: refs/heads/main\n").unwrap();
    let manager = SessionManager::new(temp.path().join("sessions"));
    let session = manager.open("footer-session").unwrap();
    let mut ui_state = state::MissionControlState {
        footer_git_branch: Some("old".to_string()),
        ..Default::default()
    };

    apply_footer_context(&mut ui_state, Some(&session), Some("Title"), temp.path());

    assert_eq!(ui_state.footer_git_branch.as_deref(), Some("old"));
    assert_eq!(ui_state.footer_session, "Title  [foot...sion]");
    assert_eq!(ui_state.footer_cwd, temp.path().display().to_string());
}

#[test]
fn refresh_footer_git_branch_detects_branch_change() {
    let temp = tempfile::TempDir::new().unwrap();
    let git_dir = temp.path().join(".git");
    fs::create_dir(&git_dir).unwrap();
    fs::write(git_dir.join("HEAD"), "ref: refs/heads/main\n").unwrap();
    let mut ui_state = state::MissionControlState::default();

    assert!(refresh_footer_git_branch(&mut ui_state, temp.path()));
    assert_eq!(ui_state.footer_git_branch.as_deref(), Some("main"));

    fs::write(git_dir.join("HEAD"), "ref: refs/heads/other\n").unwrap();
    assert!(refresh_footer_git_branch(&mut ui_state, temp.path()));
    assert_eq!(ui_state.footer_git_branch.as_deref(), Some("other"));
    assert!(!refresh_footer_git_branch(&mut ui_state, temp.path()));
}

#[test]
fn drain_stale_tui_events_preserves_critical_run_finished() {
    let (sender, receiver) = bounded::<TuiEvent>(4);
    sender
        .send(TuiEvent::Output(OutputEvent::AssistantDelta {
            text: "streaming".to_string(),
        }))
        .unwrap();
    sender
        .send(TuiEvent::RunFinished {
            worker_id: 0,
            final_event: None,
        })
        .unwrap();

    let mut pending = VecDeque::new();
    preserve_critical_tui_events(&receiver, &mut pending);

    assert!(matches!(
        pending.pop_front(),
        Some(TuiEvent::RunFinished {
            worker_id: 0,
            final_event: None,
        })
    ));
    assert!(receiver.try_recv().is_err());
    assert!(pending.is_empty());
}

#[test]
fn execute_new_session_command_switches_session_and_resets_ui() {
    let temp = tempfile::TempDir::new().unwrap();
    let mut shell_state = ShellState::new(
        SessionManager::new(temp.path().join("sessions")),
        None,
        temp.path().to_path_buf(),
        "test-model".to_string(),
        crate::config::AuthState::Missing {
            provider: "openai".to_string(),
        },
    );
    let mut ui_state = state::MissionControlState {
        ..Default::default()
    };
    ui_state.apply_output_event(&OutputEvent::UserPrompt {
        text: "old".to_string(),
    });
    ui_state.apply_activity_event(ActivityEvent::Started {
        id: crate::output::ActivityId::new("old-tool"),
        parent_id: None,
        kind: crate::output::ActivityKind::Tool,
        status: crate::output::ActivityStatus::Running,
        metadata: crate::output::ActivityMetadata::new("old tool"),
    });

    let status = execute_new_session_command(&mut shell_state, &mut ui_state).unwrap();

    let session_id = shell_state.active_session_id().unwrap();
    assert!(status.starts_with("new session: "));
    assert!(status.ends_with(session_id));
    assert!(ui_state.transcript.is_empty());
    assert_eq!(ui_state.selected_activity_text(), "No activity selected.");
    assert!(ui_state.nodes.is_empty());
    assert_eq!(ui_state.help_offset(), 0);
}

#[test]
fn hydration_snapshot_preserves_transcript_index_and_reasoning_identity_state() {
    let temp = tempfile::TempDir::new().unwrap();
    let session_id = "snapshot-rollover";
    let mut events = (0..500)
        .map(|index| {
            crate::sessions::SessionEvent::new(
                "user_input",
                session_id.to_string(),
                temp.path().to_path_buf(),
                serde_json::json!({"text": format!("prompt {index}")}),
            )
        })
        .collect::<Vec<_>>();
    events.push(crate::sessions::SessionEvent::new(
        "reasoning_summary",
        session_id.to_string(),
        temp.path().to_path_buf(),
        serde_json::json!({"text":"summary","item_id":"rs_1","turn_id":"turn_1"}),
    ));
    let snapshot = hydrate_session_history_snapshot(
        &events,
        &crate::config::InjectedContentSettings::default(),
    );
    assert!(snapshot.transcript.index_base() > 0);
    assert_eq!(snapshot.thinking_transcript_identities.len(), 1);

    let expected_base = snapshot.transcript.index_base();
    let expected_identities = snapshot.thinking_transcript_identities.clone();
    let expected_timestamps = snapshot.transcript.timestamps().clone();
    let mut ui_state = state::MissionControlState {
        context_usage: Some(state::ContextUsageState {
            current_tokens: 12_345,
            max_tokens: 196_000,
            reasoning_tokens: Some(7),
            source: crate::output::ContextUsageSource::ProviderExact,
            request_sequence: 4,
        }),
        ..Default::default()
    };
    ui_state.reset_for_new_session();
    apply_session_hydration_snapshot(&mut ui_state, snapshot);

    assert_eq!(ui_state.transcript.index_base(), expected_base);
    assert_eq!(ui_state.thinking_transcript_identities, expected_identities);
    assert_eq!(ui_state.transcript.timestamps(), &expected_timestamps);
    assert_eq!(ui_state.context_usage, None);
    assert!(ui_state.transcript_absolute_index(0).is_some());
}

#[test]
fn session_picker_rows_are_newest_first_and_mark_active() {
    let temp = tempfile::TempDir::new().unwrap();
    let manager = SessionManager::new(temp.path().join("sessions"));
    let old = manager.open("old-session").unwrap();
    let new = manager.open("new-session").unwrap();
    let mut old_event = crate::sessions::SessionEvent::new(
        "diagnostic",
        old.id().to_string(),
        temp.path().to_path_buf(),
        serde_json::json!({}),
    );
    old_event.timestamp =
        chrono::TimeZone::with_ymd_and_hms(&chrono::Utc, 2024, 1, 1, 0, 0, 0).unwrap();
    old.append(&old_event).unwrap();
    let mut new_event = crate::sessions::SessionEvent::new(
        "diagnostic",
        new.id().to_string(),
        temp.path().to_path_buf(),
        serde_json::json!({}),
    );
    new_event.timestamp =
        chrono::TimeZone::with_ymd_and_hms(&chrono::Utc, 2024, 1, 2, 0, 0, 0).unwrap();
    new.append(&new_event).unwrap();

    let _writer = new.try_frontend_writer().unwrap().unwrap();
    let rows = session_picker_rows(&manager, Some(old.id()), temp.path()).unwrap();

    assert_eq!(
        rows.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(),
        vec!["new-session", "old-session"]
    );
    assert!(!rows[0].is_current);
    assert!(rows[1].is_current);
    assert!(new.try_frontend_writer().unwrap().is_none());
}

#[test]
fn session_picker_rows_filter_by_current_session_path_and_hide_missing_path() {
    let temp = tempfile::TempDir::new().unwrap();
    let manager = SessionManager::new(temp.path().join("sessions"));
    let current = temp.path().join("current");
    let other = temp.path().join("other");
    fs::create_dir_all(&current).unwrap();
    fs::create_dir_all(&other).unwrap();

    let matching = manager.open("matching-session").unwrap();
    matching
        .append(&crate::sessions::SessionEvent::new(
            "diagnostic",
            matching.id().to_string(),
            current.clone(),
            serde_json::json!({}),
        ))
        .unwrap();
    let hidden = manager.open("hidden-session").unwrap();
    hidden
        .append(&crate::sessions::SessionEvent::new(
            "diagnostic",
            hidden.id().to_string(),
            other,
            serde_json::json!({}),
        ))
        .unwrap();
    let legacy = manager.open("legacy-session").unwrap();
    let mut legacy_event = crate::sessions::SessionEvent::new(
        "diagnostic",
        legacy.id().to_string(),
        current.clone(),
        serde_json::json!({}),
    );
    legacy_event.session_path = None;
    fs::create_dir_all(legacy.path().parent().unwrap()).unwrap();
    fs::write(
        legacy.path(),
        format!("{}\n", serde_json::to_string(&legacy_event).unwrap()),
    )
    .unwrap();

    let rows = session_picker_rows(&manager, None, &current).unwrap();

    assert_eq!(
        rows.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(),
        vec!["matching-session"]
    );
}

#[test]
fn session_picker_rows_use_indexed_session_title_lookup() {
    let temp = tempfile::TempDir::new().unwrap();
    let manager = SessionManager::new(temp.path().join("sessions"));
    let session = manager.open("titled-session").unwrap();
    session
        .append(&crate::sessions::SessionEvent::new(
            "session_title",
            session.id().to_string(),
            temp.path().to_path_buf(),
            serde_json::json!({"title":"Old durable title"}),
        ))
        .unwrap();
    for index in 0..140 {
        session
            .append(&crate::sessions::SessionEvent::new(
                "diagnostic",
                session.id().to_string(),
                temp.path().to_path_buf(),
                serde_json::json!({"message": format!("{}-{index}", "x".repeat(2048))}),
            ))
            .unwrap();
    }

    let rows = session_picker_rows(&manager, None, temp.path()).unwrap();

    assert_eq!(rows.len(), 1);
    assert!(rows[0].label.contains("Old durable title"));
    assert!(rows[0].label.contains("titl...sion"));
}

#[test]
fn session_preview_extracts_first_and_most_recent_messages_with_redaction() {
    let temp = tempfile::TempDir::new().unwrap();
    let manager = SessionManager::new(temp.path().join("sessions"));
    let session = manager.open("preview-session").unwrap();
    session
        .append(&crate::sessions::SessionEvent::new(
            "session_title",
            session.id().to_string(),
            temp.path().to_path_buf(),
            serde_json::json!({"title":"Ignore me"}),
        ))
        .unwrap();
    session
        .append(&crate::sessions::SessionEvent::new(
            "user_input",
            session.id().to_string(),
            temp.path().to_path_buf(),
            serde_json::json!({"text":"first prompt sk-1234567890abcdef1234567890abcdef"}),
        ))
        .unwrap();
    session
        .append(&crate::sessions::SessionEvent::new(
            "tool_result",
            session.id().to_string(),
            temp.path().to_path_buf(),
            serde_json::json!({"content":"ignore tool"}),
        ))
        .unwrap();
    session
        .append(&crate::sessions::SessionEvent::new(
            "assistant_output",
            session.id().to_string(),
            temp.path().to_path_buf(),
            serde_json::json!({"text":"latest answer bearer secret-token"}),
        ))
        .unwrap();

    let preview = load_session_preview(&session);

    let state::SessionPreviewState::Ready(preview) = preview else {
        panic!("expected ready preview");
    };
    assert_eq!(preview.first.role, "user");
    assert!(preview.first.text.contains("first prompt"));
    assert!(
        !preview
            .first
            .text
            .contains("sk-1234567890abcdef1234567890abcdef")
    );
    let recent = preview.most_recent.unwrap();
    assert_eq!(recent.role, "assistant");
    assert!(recent.text.contains("latest answer"));
    assert!(!recent.text.contains("secret-token"));
}

#[test]
fn session_preview_single_message_is_not_duplicated() {
    let temp = tempfile::TempDir::new().unwrap();
    let manager = SessionManager::new(temp.path().join("sessions"));
    let session = manager.open("single-preview-session").unwrap();
    session
        .append(&crate::sessions::SessionEvent::new(
            "user_input",
            session.id().to_string(),
            temp.path().to_path_buf(),
            serde_json::json!({"text":"only message"}),
        ))
        .unwrap();

    let state::SessionPreviewState::Ready(preview) = load_session_preview(&session) else {
        panic!("expected ready preview");
    };

    assert_eq!(preview.first.text, "only message");
    assert!(preview.most_recent.is_none());
}

#[test]
fn session_preview_many_irrelevant_events_is_bounded() {
    let temp = tempfile::TempDir::new().unwrap();
    let manager = SessionManager::new(temp.path().join("sessions"));
    let session = manager.open("bounded-preview-session").unwrap();
    for index in 0..(SESSION_PREVIEW_MAX_FORWARD_EVENTS + 20) {
        session
            .append(&crate::sessions::SessionEvent::new(
                "diagnostic",
                session.id().to_string(),
                temp.path().to_path_buf(),
                serde_json::json!({"message": format!("ignore {index}")}),
            ))
            .unwrap();
    }

    let preview = load_session_preview(&session);

    assert!(matches!(preview, state::SessionPreviewState::Partial(_)));
}

#[test]
fn session_preview_large_session_is_bounded() {
    let temp = tempfile::TempDir::new().unwrap();
    let manager = SessionManager::new(temp.path().join("sessions"));
    let session = manager.open("large-preview-session").unwrap();
    for index in 0..(SESSION_PREVIEW_MAX_FORWARD_EVENTS + 1) {
        session
            .append(&crate::sessions::SessionEvent::new(
                "diagnostic",
                session.id().to_string(),
                temp.path().to_path_buf(),
                serde_json::json!({"message": "x".repeat(32), "index": index}),
            ))
            .unwrap();
    }
    session
        .append(&crate::sessions::SessionEvent::new(
            "assistant_output",
            session.id().to_string(),
            temp.path().to_path_buf(),
            serde_json::json!({"text":"tail answer"}),
        ))
        .unwrap();

    let preview = load_session_preview(&session);

    let state::SessionPreviewState::Partial(partial) = preview else {
        panic!("expected partial preview");
    };
    assert!(partial.first.is_none());
    assert_eq!(partial.most_recent.unwrap().text, "tail answer");
}

#[test]
fn session_preview_malformed_payload_is_sanitized() {
    let temp = tempfile::TempDir::new().unwrap();
    let manager = SessionManager::new(temp.path().join("sessions"));
    let session = manager.open("malformed-preview-session").unwrap();
    fs::create_dir_all(session.path().parent().unwrap()).unwrap();
    fs::write(
        session.path(),
        "not json with /tmp/private/path and sk-1234567890abcdef\n",
    )
    .unwrap();

    let preview = load_session_preview(&session);

    let state::SessionPreviewState::Error(error) = preview else {
        panic!("expected preview error");
    };
    assert!(error.contains("malformed session event"));
    assert!(!error.contains("/tmp/private/path"));
    assert!(!error.contains("sk-1234567890abcdef"));
}

#[test]
fn session_preview_empty_when_no_conversational_messages() {
    let temp = tempfile::TempDir::new().unwrap();
    let manager = SessionManager::new(temp.path().join("sessions"));
    let session = manager.open("empty-preview-session").unwrap();
    session
        .append(&crate::sessions::SessionEvent::new(
            "session_title",
            session.id().to_string(),
            temp.path().to_path_buf(),
            serde_json::json!({"title":"Only title"}),
        ))
        .unwrap();

    assert!(matches!(
        load_session_preview(&session),
        state::SessionPreviewState::Empty
    ));
}

#[test]
fn session_picker_rows_do_not_preload_every_preview() {
    let temp = tempfile::TempDir::new().unwrap();
    let manager = SessionManager::new(temp.path().join("sessions"));
    let session = manager.open("no-eager-preview-session").unwrap();
    session
        .append(&crate::sessions::SessionEvent::new(
            "user_input",
            session.id().to_string(),
            temp.path().to_path_buf(),
            serde_json::json!({"text":"not loaded yet"}),
        ))
        .unwrap();

    let rows = session_picker_rows(&manager, None, temp.path()).unwrap();

    assert_eq!(rows.len(), 1);
    assert!(rows[0].preview.is_none());
}

#[test]
fn session_picker_rows_empty_when_no_sessions() {
    let temp = tempfile::TempDir::new().unwrap();
    let manager = SessionManager::new(temp.path().join("sessions"));
    assert!(
        session_picker_rows(&manager, None, temp.path())
            .unwrap()
            .is_empty()
    );
}

#[test]
fn busy_switch_preserves_active_session_draft_history_and_writer() {
    let temp = tempfile::TempDir::new().unwrap();
    let manager = SessionManager::new(temp.path().join("sessions"));
    let active = manager.create().unwrap().admit_standalone_writer().unwrap();
    let target = manager.create().unwrap();
    target
        .append(&crate::sessions::SessionEvent::new(
            "user_input",
            target.id().to_owned(),
            temp.path().to_path_buf(),
            serde_json::json!({"text": "target history"}),
        ))
        .unwrap();
    let target_writer = target.try_frontend_writer().unwrap().unwrap();
    let original = fs::read(target.path()).unwrap();
    let error = start_session_switch_load(&manager, None, target.id()).unwrap_err();
    assert!(error.contains("session is busy"));
    let mut shell = ShellState::new(
        manager,
        Some(active.clone()),
        temp.path().to_path_buf(),
        "test-model".into(),
        crate::config::AuthState::Missing {
            provider: "openai".into(),
        },
    );
    let mut ui = state::MissionControlState::default();
    ui.set_prompt_text("unsent draft", 12);
    let (_sender, receiver) = bounded::<TuiEvent>(4);
    let error = execute_switch_session_command(
        &mut shell,
        &mut ui,
        target.id(),
        &receiver,
        &mut VecDeque::new(),
    )
    .unwrap_err();
    assert!(error.to_string().contains("session is busy"));
    assert_eq!(shell.active_session_id(), Some(active.id()));
    assert_eq!(ui.prompt_plain_text(), "unsent draft");
    assert!(!ui.transcript.contains("target history"));
    assert_eq!(fs::read(target.path()).unwrap(), original);
    assert!(active.try_frontend_writer().unwrap().is_none());
    drop(target_writer);
    let loaded = start_session_switch_load(&shell.session_manager, None, target.id()).unwrap();
    assert!(target.try_frontend_writer().unwrap().is_none());
    drop(loaded);
    assert!(target.try_frontend_writer().unwrap().is_some());
}

#[test]
fn selecting_session_tolerates_malformed_jsonl_lines() {
    let temp = tempfile::TempDir::new().unwrap();
    let manager = SessionManager::new(temp.path().join("sessions"));
    let active = manager.open("active-session").unwrap();
    let target = manager.open("target-session").unwrap();
    active
        .append(&crate::sessions::SessionEvent::new(
            "diagnostic",
            active.id().to_string(),
            temp.path().to_path_buf(),
            serde_json::json!({}),
        ))
        .unwrap();
    let prompt = crate::sessions::SessionEvent::new(
        "user_input",
        target.id().to_string(),
        temp.path().to_path_buf(),
        serde_json::json!({"text":"target prompt"}),
    );
    fs::create_dir_all(target.path().parent().unwrap()).unwrap();
    fs::write(
        target.path(),
        format!("not json\n{}\n", serde_json::to_string(&prompt).unwrap()),
    )
    .unwrap();
    crate::sessions::secure_test_session_root(target.path().parent().unwrap());
    let (_sender, receiver) = bounded::<TuiEvent>(4);
    let mut shell_state = ShellState::new(
        manager,
        Some(active.clone()),
        temp.path().to_path_buf(),
        "test-model".to_string(),
        crate::config::AuthState::Missing {
            provider: "openai".to_string(),
        },
    );
    let mut ui_state = state::MissionControlState::default();

    let status = execute_switch_session_command(
        &mut shell_state,
        &mut ui_state,
        target.id(),
        &receiver,
        &mut VecDeque::new(),
    )
    .unwrap();

    assert!(status.contains("switched session"));
    assert_eq!(shell_state.active_session_id(), Some(target.id()));
    assert!(ui_state.transcript.contains("you: target prompt"));
    assert!(
        ui_state
            .transcript
            .iter()
            .any(|line| line.contains("failed to parse session JSONL"))
    );
}

#[test]
fn selecting_session_caps_malformed_jsonl_warnings() {
    let temp = tempfile::TempDir::new().unwrap();
    let manager = SessionManager::new(temp.path().join("sessions"));
    let active = manager.open("active-session").unwrap();
    let target = manager.open("target-session").unwrap();
    active
        .append(&crate::sessions::SessionEvent::new(
            "diagnostic",
            active.id().to_string(),
            temp.path().to_path_buf(),
            serde_json::json!({}),
        ))
        .unwrap();
    let prompt = crate::sessions::SessionEvent::new(
        "user_input",
        target.id().to_string(),
        temp.path().to_path_buf(),
        serde_json::json!({"text":"target prompt"}),
    );
    fs::create_dir_all(target.path().parent().unwrap()).unwrap();
    let mut lines = (0..100)
        .map(|index| format!("not json {index}"))
        .collect::<Vec<_>>();
    lines.push(serde_json::to_string(&prompt).unwrap());
    fs::write(target.path(), format!("{}\n", lines.join("\n"))).unwrap();
    crate::sessions::secure_test_session_root(target.path().parent().unwrap());
    let (_sender, receiver) = bounded::<TuiEvent>(4);
    let mut shell_state = ShellState::new(
        manager,
        Some(active.clone()),
        temp.path().to_path_buf(),
        "test-model".to_string(),
        crate::config::AuthState::Missing {
            provider: "openai".to_string(),
        },
    );
    let mut ui_state = state::MissionControlState::default();

    execute_switch_session_command(
        &mut shell_state,
        &mut ui_state,
        target.id(),
        &receiver,
        &mut VecDeque::new(),
    )
    .unwrap();

    assert_eq!(shell_state.active_session_id(), Some(target.id()));
    assert!(ui_state.transcript.contains("you: target prompt"));
    let warning_count = ui_state
        .transcript
        .iter()
        .filter(|line| line.contains("failed to parse session JSONL"))
        .count();
    assert_eq!(warning_count, 63);
    assert!(
        ui_state
            .transcript
            .iter()
            .any(|line| line.contains("omitted 36 additional"))
    );
}

#[test]
fn selecting_oversized_session_fails_before_hydration() {
    let temp = tempfile::TempDir::new().unwrap();
    let manager = SessionManager::new(temp.path().join("sessions"));
    let active = manager.open("active-session").unwrap();
    let target = manager.open("target-session").unwrap();
    active
        .append(&crate::sessions::SessionEvent::new(
            "diagnostic",
            active.id().to_string(),
            temp.path().to_path_buf(),
            serde_json::json!({}),
        ))
        .unwrap();
    fs::write(target.path(), "x".repeat(SESSION_SWITCH_MAX_BYTES + 1)).unwrap();
    crate::sessions::secure_test_session_root(target.path().parent().unwrap());
    let (_sender, receiver) = bounded::<TuiEvent>(4);
    let mut shell_state = ShellState::new(
        manager,
        Some(active.clone()),
        temp.path().to_path_buf(),
        "test-model".to_string(),
        crate::config::AuthState::Missing {
            provider: "openai".to_string(),
        },
    );
    let mut ui_state = state::MissionControlState::default();

    let error = execute_switch_session_command(
        &mut shell_state,
        &mut ui_state,
        target.id(),
        &receiver,
        &mut VecDeque::new(),
    )
    .unwrap_err();

    assert!(
        error
            .to_string()
            .contains("session JSONL tolerant read limit exceeded")
    );
    assert_eq!(shell_state.active_session_id(), Some(active.id()));
    assert!(ui_state.transcript.is_empty());
}

#[test]
fn round_five_session_switch_hydrates_completed_tool_row() {
    let temp = tempfile::TempDir::new().unwrap();
    let manager = SessionManager::new(temp.path().join("sessions"));
    let active = manager.open("active-session").unwrap();
    let target = manager.open("target-session").unwrap();
    active
        .append(&crate::sessions::SessionEvent::new(
            "diagnostic",
            active.id().to_string(),
            temp.path().to_path_buf(),
            serde_json::json!({}),
        ))
        .unwrap();
    target
        .append(&crate::sessions::SessionEvent::new(
            "session_title",
            target.id().to_string(),
            temp.path().to_path_buf(),
            serde_json::json!({"title":"Target durable title"}),
        ))
        .unwrap();
    target
        .append(&crate::sessions::SessionEvent::new(
            "user_input",
            target.id().to_string(),
            temp.path().to_path_buf(),
            serde_json::json!({"text":"target prompt"}),
        ))
        .unwrap();
    target
        .append(&crate::sessions::SessionEvent::new(
            "assistant_output",
            target.id().to_string(),
            temp.path().to_path_buf(),
            serde_json::json!({"text":"target answer"}),
        ))
        .unwrap();
    target
        .append(&crate::sessions::SessionEvent::new(
            "tool_call",
            target.id().to_string(),
            temp.path().to_path_buf(),
            serde_json::json!({"id":"call_1","name":"read","arguments":{"path":"file.txt"}}),
        ))
        .unwrap();
    target
        .append(&crate::sessions::SessionEvent::new(
            "tool_result",
            target.id().to_string(),
            temp.path().to_path_buf(),
            serde_json::json!({"call_id":"call_1","result":{"tool_name":"read","success":true,"content":"file body","metadata":{"bytes":9}}}),
        ))
        .unwrap();
    target.release_active_lease_for_test();
    let (sender, receiver) = bounded::<TuiEvent>(8);
    let mut shell_state = ShellState::new(
        manager,
        Some(active.clone()),
        temp.path().to_path_buf(),
        "test-model".to_string(),
        crate::config::AuthState::Missing {
            provider: "openai".to_string(),
        },
    );
    let mut ui_state = state::MissionControlState {
        transcript: state::TranscriptEntries::from(vec!["old".to_string()]),
        ..Default::default()
    };
    sender
        .send(TuiEvent::Output(OutputEvent::AssistantDelta {
            text: "queued".into(),
        }))
        .unwrap();

    let status = execute_switch_session_command(
        &mut shell_state,
        &mut ui_state,
        target.id(),
        &receiver,
        &mut VecDeque::new(),
    )
    .unwrap();

    assert_eq!(shell_state.active_session_id(), Some(target.id()));
    assert_eq!(ui_state.footer_session_id.as_deref(), Some(target.id()));
    assert_eq!(
        ui_state.footer_session,
        "Target durable title  [targ...sion]"
    );
    assert!(status.contains("switched session"));
    assert_eq!(
        ui_state.transcript,
        vec![
            "you: target prompt".to_string(),
            "assistant: target answer".to_string(),
            "tool: ✓ read file.txt • 1 line".to_string(),
        ]
    );
    assert_eq!(ui_state.visible_nodes().len(), 1);
    assert_eq!(ui_state.visible_nodes()[0].1.as_str(), "call_1");
    assert!(ui_state.selected_activity_text().contains("file body"));
    assert!(receiver.try_recv().is_err());
}

#[test]
fn selecting_deleted_session_reports_error_and_preserves_active_state() {
    let temp = tempfile::TempDir::new().unwrap();
    let manager = SessionManager::new(temp.path().join("sessions"));
    let active = manager.open("active-session").unwrap();
    active
        .append(&crate::sessions::SessionEvent::new(
            "diagnostic",
            active.id().to_string(),
            temp.path().to_path_buf(),
            serde_json::json!({}),
        ))
        .unwrap();
    let (_sender, receiver) = bounded::<TuiEvent>(4);
    let mut shell_state = ShellState::new(
        manager,
        Some(active.clone()),
        temp.path().to_path_buf(),
        "test-model".to_string(),
        crate::config::AuthState::Missing {
            provider: "openai".to_string(),
        },
    );
    let mut ui_state = state::MissionControlState {
        transcript: state::TranscriptEntries::from(vec!["keep".to_string()]),
        ..Default::default()
    };
    let error = execute_switch_session_command(
        &mut shell_state,
        &mut ui_state,
        "deleted-session",
        &receiver,
        &mut VecDeque::new(),
    )
    .unwrap_err()
    .to_string();
    assert!(error.contains("session no longer exists"));
    assert_eq!(shell_state.active_session_id(), Some(active.id()));
    assert_eq!(ui_state.transcript, vec!["keep".to_string()]);
}

#[test]
fn execute_prune_sessions_command_preserves_active_session() {
    let temp = tempfile::TempDir::new().unwrap();
    let manager = SessionManager::new(temp.path().join("sessions"));
    let active = manager.open("active-session").unwrap();
    let old = manager.open("old-session").unwrap();
    append_session_event_at(&active, temp.path(), 2020, 1, 1);
    append_session_event_at(&old, temp.path(), 2020, 1, 1);
    let shell_state = ShellState::new(
        manager,
        Some(active.clone()),
        temp.path().to_path_buf(),
        "test-model".to_string(),
        crate::config::AuthState::Missing {
            provider: "openai".to_string(),
        },
    );

    let status = execute_prune_sessions_command(
        &shell_state.session_manager,
        shell_state.active_session_id(),
        Some("1"),
    )
    .unwrap();

    assert!(status.contains("pruned 1 sessions older than 1 days"));
    assert!(status.contains("skipped active session"));
    assert!(!old.path().exists());
    assert!(active.path().exists());
}

#[test]
fn execute_prune_sessions_command_rejects_invalid_args_without_deleting() {
    let temp = tempfile::TempDir::new().unwrap();
    let manager = SessionManager::new(temp.path().join("sessions"));
    let old = manager.open("old-session").unwrap();
    append_session_event_at(&old, temp.path(), 2020, 1, 1);
    let shell_state = ShellState::new(
        manager,
        None,
        temp.path().to_path_buf(),
        "test-model".to_string(),
        crate::config::AuthState::Missing {
            provider: "openai".to_string(),
        },
    );

    let error = execute_prune_sessions_command(&shell_state.session_manager, None, Some("7 now"))
        .unwrap_err()
        .to_string();

    assert!(error.contains("usage: /prune-sessions [days]"));
    assert!(old.path().exists());
}

fn append_session_event_at(session: &Session, cwd: &Path, year: i32, month: u32, day: u32) {
    let mut event = crate::sessions::SessionEvent::new(
        "diagnostic",
        session.id().to_string(),
        cwd.to_path_buf(),
        serde_json::json!({}),
    );
    event.timestamp =
        chrono::TimeZone::with_ymd_and_hms(&chrono::Utc, year, month, day, 0, 0, 0).unwrap();
    session.append(&event).unwrap();
    session.release_active_lease_for_test();
}

#[test]
fn selecting_active_session_closes_modal_without_mutating_history() {
    let temp = tempfile::TempDir::new().unwrap();
    let manager = SessionManager::new(temp.path().join("sessions"));
    let active = manager.open("active-session").unwrap();
    active
        .append(&crate::sessions::SessionEvent::new(
            "diagnostic",
            active.id().to_string(),
            temp.path().to_path_buf(),
            serde_json::json!({}),
        ))
        .unwrap();
    let (_sender, receiver) = bounded::<TuiEvent>(4);
    let mut shell_state = ShellState::new(
        manager,
        Some(active.clone()),
        temp.path().to_path_buf(),
        "test-model".to_string(),
        crate::config::AuthState::Missing {
            provider: "openai".to_string(),
        },
    );
    let mut ui_state = state::MissionControlState::default();
    ui_state.open_session_picker(
        vec![state::SessionPickerRow {
            id: active.id().into(),
            label: active.id().into(),
            is_current: true,
            preview: None,
        }],
        1,
    );
    let before = active.read_events().unwrap().len();
    let status = execute_switch_session_command(
        &mut shell_state,
        &mut ui_state,
        active.id(),
        &receiver,
        &mut VecDeque::new(),
    )
    .unwrap();
    assert!(status.contains("session unchanged"));
    assert!(!ui_state.session_picker_visible());
    assert_eq!(active.read_events().unwrap().len(), before);
}
#[test]
fn session_preview_prefers_failed_turn_assistant_text() {
    let temp = tempfile::TempDir::new().unwrap();
    let manager = SessionManager::new(temp.path().join("sessions"));
    let session = manager.open("failed-preview-session").unwrap();
    for (kind, payload) in [
        ("user_input", serde_json::json!({"text":"prompt"})),
        (
            "assistant_chunk",
            serde_json::json!({"text":"partial answer"}),
        ),
        (
            "turn_status",
            serde_json::json!({"status":"failed","assistant_text":"authoritative failure text"}),
        ),
    ] {
        session
            .append(&crate::sessions::SessionEvent::new(
                kind,
                session.id().to_string(),
                temp.path().to_path_buf(),
                payload,
            ))
            .unwrap();
    }

    let state::SessionPreviewState::Ready(preview) = load_session_preview(&session) else {
        panic!("expected ready preview");
    };
    assert_eq!(preview.first.text, "prompt");
    assert_eq!(
        preview.most_recent.unwrap().text,
        "authoritative failure text"
    );
}
#[test]
fn session_preview_does_not_fall_back_past_unanswered_latest_prompt() {
    let temp = tempfile::TempDir::new().unwrap();
    let manager = SessionManager::new(temp.path().join("sessions"));
    let session = manager.open("unanswered-preview-session").unwrap();
    for (kind, payload) in [
        ("user_input", serde_json::json!({"text":"old prompt"})),
        ("assistant_output", serde_json::json!({"text":"old answer"})),
        ("user_input", serde_json::json!({"text":"latest prompt"})),
    ] {
        session
            .append(&crate::sessions::SessionEvent::new(
                kind,
                session.id().to_string(),
                temp.path().to_path_buf(),
                payload,
            ))
            .unwrap();
    }

    let state::SessionPreviewState::Ready(preview) = load_session_preview(&session) else {
        panic!("expected ready preview");
    };
    assert_eq!(preview.first.text, "old prompt");
    assert!(preview.most_recent.is_none());
}

#[test]
fn session_preview_uses_completed_output_or_chunk_fallback() {
    let cases = [
        (
            "chunk-only with empty terminal text",
            vec![
                ("user_input", serde_json::json!({"text":"prompt"})),
                ("assistant_chunk", serde_json::json!({"text":"partial "})),
                (
                    "assistant_chunk",
                    serde_json::json!({"text":"answer\nnext"}),
                ),
                ("assistant_chunk", serde_json::json!({"text":"\n"})),
                (
                    "turn_status",
                    serde_json::json!({"status":"canceled","assistant_text":"  "}),
                ),
            ],
            "partial answer\nnext",
        ),
        (
            "completed output replaces chunks",
            vec![
                ("user_input", serde_json::json!({"text":"prompt"})),
                ("assistant_chunk", serde_json::json!({"text":"partial"})),
                (
                    "assistant_output",
                    serde_json::json!({"text":"completed answer"}),
                ),
            ],
            "completed answer",
        ),
    ];

    for (case, events, expected) in cases {
        let temp = tempfile::TempDir::new().unwrap();
        let manager = SessionManager::new(temp.path().join("sessions"));
        let session = manager.open("preview-fallback-session").unwrap();
        for (kind, payload) in events {
            session
                .append(&crate::sessions::SessionEvent::new(
                    kind,
                    session.id().to_string(),
                    temp.path().to_path_buf(),
                    payload,
                ))
                .unwrap();
        }

        let state::SessionPreviewState::Ready(preview) = load_session_preview(&session) else {
            panic!("{case}: expected ready preview");
        };
        assert_eq!(preview.most_recent.unwrap().text, expected, "{case}");
    }
}

#[test]
fn released_and_development_histories_remain_available_through_compaction() {
    for development_fields in [false, true] {
        let temp = tempfile::tempdir().unwrap();
        let manager = SessionManager::new(temp.path().join("sessions"));
        manager.create().unwrap();
        let session = manager.open("released-session").unwrap();
        // Released 0.95.3 field layout; do not generate this with current serializers.
        let mut history =
            include_str!("../../../../tests/fixtures/sessions/0.95.3.jsonl").to_owned();
        if development_fields {
            history = history.replace("{\"event_type\"", "{\"format_version\":1,\"event_type\"");
        }
        fs::write(session.path(), &history).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(session.path(), fs::Permissions::from_mode(0o600)).unwrap();
        }
        assert_eq!(manager.list().unwrap()[0].id(), session.id());
        let rows = session_picker_rows(&manager, None, Path::new("/project")).unwrap();
        assert_eq!(rows[0].id, session.id());
        let state::SessionPreviewState::Ready(preview) = load_session_preview(&session) else {
            panic!("history preview unavailable");
        };
        assert_eq!(preview.first.text, "Review existing history");
        assert_eq!(
            preview.most_recent.unwrap().text,
            "History remains available"
        );
        let resumed = manager.open_existing(session.id()).unwrap();
        let loaded = load_admitted_session_switch(resumed.clone(), None, None).unwrap();
        assert!(!loaded.snapshot.transcript.is_empty());
        let replay = crate::context::build_conversation_replay(Some(&resumed)).unwrap();
        assert!(replay.items.iter().any(|item| matches!(item,
            crate::context::ProviderConversationItem::Message(message)
                if message.content == "Review existing history")));
        #[cfg(unix)]
        {
            use std::io::Read;
            let destination = temp.path().join("history.zip");
            crate::sessions::export_session(&manager, &resumed, &destination).unwrap();
            let mut archive = zip::ZipArchive::new(fs::File::open(destination).unwrap()).unwrap();
            let mut exported = String::new();
            archive
                .by_name("released-session.jsonl")
                .unwrap()
                .read_to_string(&mut exported)
                .unwrap();
            assert_eq!(exported, history);
        }
        crate::sessions::record_session_event(
            Some(&resumed),
            temp.path(),
            SessionEventKind::UserInput,
            serde_json::json!({"text": "Continue history"}),
        )
        .unwrap();
        let appended = fs::read_to_string(session.path()).unwrap();
        assert!(appended.starts_with(&history));
        let appended_event: serde_json::Value =
            serde_json::from_str(appended.lines().last().unwrap()).unwrap();
        assert!(appended_event.get("format_version").is_none());
        let cutoff = fs::metadata(session.path()).unwrap().len();
        let snapshot = resumed.prepare_compaction_snapshot().unwrap();
        crate::sessions::record_session_compaction_at_byte_offset_with_snapshot(
            &resumed,
            temp.path(),
            "Existing history summary",
            "local",
            "model",
            cutoff,
            snapshot,
        )
        .unwrap();
        assert_eq!(
            resumed.read_events().unwrap()[0].payload["summary"],
            "Existing history summary"
        );
        assert_eq!(manager.list().unwrap().len(), 1);
    }
}
