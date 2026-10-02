use super::super::tests::{
    test_app, test_app_with_initial_prompt, test_area, test_paths, test_startup_critical,
};
use super::*;

#[test]
fn update_restart_startup_restores_persisted_history_only_for_restart() {
    for restart in [false, true] {
        let temp = tempfile::TempDir::new().unwrap();
        let (sender, receiver) = bounded::<TuiEvent>(16);
        let mut app = test_app(&temp, sender);
        let session = SessionManager::new(temp.path().join("sessions"))
            .create()
            .unwrap();
        session
            .append(&crate::sessions::SessionEvent::new(
                "user_input",
                session.id().to_string(),
                temp.path().to_path_buf(),
                serde_json::json!({"text": "persisted conversation before update"}),
            ))
            .unwrap();
        app.state.current_session = Some(session);
        app.update_restart_launch = restart;
        app.startup_readiness = StartupReadiness::Loading;
        let request_id = app.start_startup_loader();
        let mut ui_state = state::MissionControlState {
            update_restart_welcome: restart,
            release_notes: Some("Fixture notes"),
            pending_startup_critical_request_id: Some(request_id),
            ..Default::default()
        };
        loop {
            let event = receiver.recv_timeout(Duration::from_secs(5)).unwrap();
            if let TuiEvent::StartupCriticalLoaded { result, .. } = event {
                app.apply_startup_critical(&mut ui_state, (*result).unwrap())
                    .unwrap();
                break;
            }
        }
        assert_eq!(ui_state.transcript.is_empty(), !restart);
        if restart {
            assert!(
                format!("{:?}", ui_state.transcript)
                    .contains("persisted conversation before update")
            );
            app.release_notes.dismiss_restart_welcome(&mut ui_state);
            assert!(!crate::tui::release_notes::shows_restart_welcome(&ui_state));
            assert!(!ui_state.transcript.is_empty());
        }
        app.cleanup_after_run().unwrap();
    }
}

#[test]
fn startup_diagnostics_sanitize_controls_redact_secrets_and_bound() {
    let secret = "startup-secret-value";
    let message = format!(
        "csi=\x1b[31mred\x1b[0m osc52=\x1b]52;c;{secret}\x07 title=\x1b]0;spoofed title\x1b\\ first\rforged\nsecond api_key={secret} {}",
        "x".repeat(800)
    );

    let diagnostic = bounded_startup_diagnostic(&message);
    assert!(!diagnostic.contains('\x1b'), "{diagnostic:?}");
    assert!(!diagnostic.contains('\r'), "{diagnostic:?}");
    assert!(!diagnostic.contains("52;c"), "{diagnostic:?}");
    assert!(!diagnostic.contains("spoofed title"), "{diagnostic:?}");
    assert!(!diagnostic.contains(secret), "{diagnostic:?}");
    assert!(!diagnostic.contains('\n'), "{diagnostic:?}");
    assert!(diagnostic.contains("first forged second"), "{diagnostic:?}");
    assert!(
        diagnostic.chars().all(|ch| !ch.is_control() || ch == '\t'),
        "{diagnostic:?}"
    );
    assert!(diagnostic.chars().count() <= 512, "{diagnostic:?}");
    assert!(diagnostic.ends_with("…"), "{diagnostic:?}");

    let fatal = startup_failure_message(&message);
    assert!(fatal.starts_with("Mission Control startup failed: "));
    assert!(!fatal.contains('\x1b'), "{fatal:?}");
    assert!(!fatal.contains('\r'), "{fatal:?}");
    assert!(!fatal.contains(secret), "{fatal:?}");
    assert!(!fatal.contains('\n'), "{fatal:?}");
}

#[test]
fn initial_prompt_is_normalized_once_before_editor_and_startup_queue() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, _receiver) = bounded::<TuiEvent>(4);

    let raw = "a\r\nb\rc\0\x1b\x7f\t\né";
    let expected = "a\nb\nc\t\né";
    let mut app = test_app_with_initial_prompt(&temp, sender.clone(), Some(raw.to_string()));
    assert_eq!(app.pending_initial_prompt.as_deref(), Some(expected));
    app.initialize_startup_prompt_queue(true);
    assert_eq!(
        app.pending_startup_prompt
            .as_ref()
            .map(|pending| pending.prompt.as_str()),
        Some(expected)
    );
    let (text, cursor) = initial_prompt_text_and_cursor(app.pending_initial_prompt.as_deref());
    let editor = state::PromptEditor::from_canonical(&text, cursor);
    assert_eq!(editor.text(), expected);
    assert_eq!(editor.cursor(), expected.len());

    let exact = "x".repeat(crate::tui::prompt_editor::MAX_PROMPT_BYTES);
    let mut exact_app = test_app_with_initial_prompt(&temp, sender, Some(exact.clone()));
    assert_eq!(
        exact_app.pending_initial_prompt.as_deref(),
        Some(exact.as_str())
    );
    exact_app.initialize_startup_prompt_queue(true);
    assert_eq!(
        exact_app
            .pending_startup_prompt
            .as_ref()
            .map(|pending| pending.prompt.len()),
        Some(crate::tui::prompt_editor::MAX_PROMPT_BYTES)
    );
}

#[test]
fn oversized_initial_prompt_is_empty_unqueued_and_reported_without_hiding_startup_state() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, _receiver) = bounded::<TuiEvent>(4);
    let mut app = test_app_with_initial_prompt(
        &temp,
        sender,
        Some("x".repeat(crate::tui::prompt_editor::MAX_PROMPT_BYTES + 1)),
    );

    assert!(app.pending_initial_prompt.is_none());
    assert!(app.initial_prompt_rejected);
    app.initialize_startup_prompt_queue(true);
    assert!(app.pending_startup_prompt.is_none());
    let editor = state::PromptEditor::from_canonical("", 0);
    assert!(editor.is_empty());
    assert_eq!(app.startup_initial_status(), state::PROMPT_TOO_LARGE_STATUS);

    let mut ui_state = state::MissionControlState::default();
    app.set_ready_status(&mut ui_state);
    assert_eq!(ui_state.status, state::PROMPT_TOO_LARGE_STATUS);

    app.startup_warning = Some("decorative startup warning".to_string());
    app.set_ready_status(&mut ui_state);
    assert!(ui_state.status.contains(state::PROMPT_TOO_LARGE_STATUS));
    assert!(ui_state.status.contains("decorative startup warning"));

    app.startup_readiness = StartupReadiness::Loading;
    app.fail_startup(&mut ui_state, "critical startup failure");
    assert!(ui_state.status.contains("Mission Control startup failed"));
    assert!(ui_state.status.contains(state::PROMPT_TOO_LARGE_STATUS));
}

fn loaded_decorative(_temp: &tempfile::TempDir) -> TuiStartupDecorative {
    TuiStartupDecorative {
        prompt_history: Default::default(),
        active_session_id: None,
        session_generation: 0,
        active_latest_title: Some("Loaded title".to_string()),
        file_autocomplete_candidates: vec![state::AutocompleteCandidate::file_tag("src/lib.rs")],
        skill_autocomplete_candidates: vec![state::AutocompleteCandidate::skill_tag("rust-dev")],
        thinking_levels: vec![crate::thinking::ThinkingLevel::Default],
        context_max_tokens: crate::context::ContextBudget::default().max_tokens,
        footer_git_branch: Some("main".to_string()),
        provider: "openai-codex".to_string(),
        model: "gpt-5.5".to_string(),
        fast_mode_service_tier: Some("priority".to_string()),
        warning: None,
    }
}

fn complete_initial_prompt_flush(app: &mut MissionControlApp) {
    let (sender, receiver) = bounded(1);
    sender.send(()).unwrap();
    app.initial_prompt_flush_ack = Some(receiver);
}

#[test]
fn startup_loaded_applies_once_and_stale_request_is_ignored() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, _receiver) = bounded::<TuiEvent>(4);
    let mut app = test_app(&temp, sender);
    let mut ui_state = state::MissionControlState {
        pending_startup_critical_request_id: Some(2),
        pending_startup_decorative_request_id: Some(2),
        status: "starting Mission Control…".to_string(),
        ..Default::default()
    };
    let mut autocomplete_candidates = tui_autocomplete_candidates(&app.commands);
    let mut result = DrainResult::default();

    apply_control_event_to_state(
        &mut ui_state,
        TuiEvent::StartupCriticalLoaded {
            request_id: 1,
            result: Box::new(Ok(test_startup_critical())),
        },
        &mut result,
    );
    assert!(result.startup_critical_loaded.is_empty());
    assert_eq!(ui_state.status, "starting Mission Control…");

    apply_control_event_to_state(
        &mut ui_state,
        TuiEvent::StartupCriticalLoaded {
            request_id: 2,
            result: Box::new(Ok(test_startup_critical())),
        },
        &mut result,
    );
    apply_control_event_to_state(
        &mut ui_state,
        TuiEvent::StartupDecorativeLoaded {
            request_id: 2,
            result: Box::new(Ok(loaded_decorative(&temp))),
        },
        &mut result,
    );
    assert_eq!(result.startup_critical_loaded.len(), 1);
    assert_eq!(result.startup_decorative_loaded.len(), 1);
    assert!(app.handle_startup_drain(&mut ui_state, &mut result, &mut autocomplete_candidates));
    assert_eq!(app.startup_readiness, StartupReadiness::Ready);
    assert_eq!(ui_state.footer_git_branch.as_deref(), Some("main"));
    assert!(
        autocomplete_candidates
            .iter()
            .any(|candidate| candidate.name == "src/lib.rs")
    );
}

#[test]
fn decorative_title_does_not_replace_live_title_update() {
    let temp = tempfile::TempDir::new().unwrap();
    let manager = SessionManager::new(temp.path().join("sessions"));
    let active = manager.create().unwrap();
    let (sender, _receiver) = bounded::<TuiEvent>(4);
    let mut app = test_app(&temp, sender);
    app.state.session_manager = manager;
    app.state.current_session = Some(active.clone());

    let mut ui_state = state::MissionControlState {
        footer_session: crate::tui::sessions::commands::short_session_id(active.id()),
        footer_session_id: Some(active.id().to_string()),
        pending_startup_decorative_request_id: Some(1),
        ..Default::default()
    };
    let mut result = DrainResult::default();
    apply_control_event_to_state(
        &mut ui_state,
        TuiEvent::SessionTitleUpdated {
            session_id: active.id().to_string(),
            title: "Live title".to_string(),
        },
        &mut result,
    );
    let mut loaded = loaded_decorative(&temp);
    loaded.active_session_id = Some(active.id().to_string());
    loaded.session_generation = app.session_generation;
    loaded.active_latest_title = Some("Stale startup title".to_string());
    apply_control_event_to_state(
        &mut ui_state,
        TuiEvent::StartupDecorativeLoaded {
            request_id: 1,
            result: Box::new(Ok(loaded)),
        },
        &mut result,
    );

    let mut autocomplete_candidates = Vec::new();
    assert!(app.handle_startup_drain(&mut ui_state, &mut result, &mut autocomplete_candidates,));
    assert_eq!(
        ui_state.footer_session,
        format!(
            "Live title  [{}]",
            crate::tui::sessions::commands::short_session_id(active.id())
        )
    );
}

#[test]
fn decorative_title_from_previous_session_generation_is_ignored() {
    let temp = tempfile::TempDir::new().unwrap();
    let manager = SessionManager::new(temp.path().join("sessions"));
    let initial = manager.create().unwrap();
    let target = manager.create().unwrap();
    let (sender, _receiver) = bounded::<TuiEvent>(4);
    let mut app = test_app(&temp, sender);
    app.state.session_manager = manager;
    app.state.current_session = Some(initial.clone());

    let mut loaded = loaded_decorative(&temp);
    loaded.active_session_id = Some(initial.id().to_string());
    loaded.session_generation = app.session_generation;
    loaded.active_latest_title = Some("Old session title".to_string());

    app.state.current_session = Some(target.clone());
    app.session_generation = app.session_generation.saturating_add(1);
    let mut ui_state = state::MissionControlState {
        footer_session: crate::tui::sessions::commands::short_session_id(target.id()),
        footer_session_id: Some(target.id().to_string()),
        pending_startup_decorative_request_id: Some(1),
        ..Default::default()
    };
    let mut result = DrainResult::default();
    apply_control_event_to_state(
        &mut ui_state,
        TuiEvent::StartupDecorativeLoaded {
            request_id: 1,
            result: Box::new(Ok(loaded)),
        },
        &mut result,
    );

    let mut autocomplete_candidates = Vec::new();
    assert!(app.handle_startup_drain(&mut ui_state, &mut result, &mut autocomplete_candidates,));
    assert_eq!(
        ui_state.footer_session,
        crate::tui::sessions::commands::short_session_id(target.id())
    );
}

#[test]
fn decorative_startup_result_does_not_gate_readiness_or_enter_transcript() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, _receiver) = bounded::<TuiEvent>(4);
    let mut app = test_app(&temp, sender);
    app.startup_readiness = StartupReadiness::Loading;
    let mut ui_state = state::MissionControlState {
        pending_startup_decorative_request_id: Some(1),
        status: "starting Mission Control…".to_string(),
        ..Default::default()
    };
    let mut loaded = loaded_decorative(&temp);
    loaded.warning = Some("decorative warning: Bearer sk-secret".to_string());
    let mut result = DrainResult::default();

    apply_control_event_to_state(
        &mut ui_state,
        TuiEvent::StartupDecorativeLoaded {
            request_id: 1,
            result: Box::new(Ok(loaded)),
        },
        &mut result,
    );
    let mut autocomplete_candidates = Vec::new();

    assert!(app.handle_startup_drain(&mut ui_state, &mut result, &mut autocomplete_candidates,));
    assert_eq!(app.startup_readiness, StartupReadiness::Loading);
    let transcript = ui_state.transcript_visual_text();
    assert!(!transcript.contains("decorative warning"), "{transcript}");
    assert!(!transcript.contains("sk-secret"), "{transcript}");
    assert!(
        app.startup_warning
            .as_deref()
            .is_some_and(|warning| !warning.contains("sk-secret"))
    );
}
#[test]
fn stale_decorative_fast_mode_evidence_keeps_current_model_state() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, _receiver) = bounded::<TuiEvent>(4);
    let mut app = test_app(&temp, sender);
    app.settings.fast.enabled = true;

    let mut ui_state = state::MissionControlState {
        provider: crate::providers::OPENAI_CODEX_PROVIDER.to_string(),
        model: "gpt-5.5".to_string(),
        provider_ready: true,
        fast_mode_enabled: true,
        fast_mode_capable: true,
        fast_mode_effective: true,
        context_usage: Some(state::ContextUsageState {
            current_tokens: 2_000,
            max_tokens: 196_000,
            reasoning_tokens: None,
            source: crate::output::ContextUsageSource::ProviderExact,
            request_sequence: 1,
        }),
        ..Default::default()
    };
    let mut loaded = loaded_decorative(&temp);
    loaded.model = "gpt-5.4".to_string();
    loaded.fast_mode_service_tier = None;
    let mut result = DrainResult::default();
    result.startup_decorative_loaded.push((1, Ok(loaded)));
    let mut autocomplete_candidates = Vec::new();

    assert!(app.handle_startup_drain(&mut ui_state, &mut result, &mut autocomplete_candidates,));
    assert!(ui_state.fast_mode_enabled);
    assert!(ui_state.fast_mode_capable);
    assert!(ui_state.fast_mode_effective);
    assert_eq!(ui_state.context_usage.unwrap().max_tokens, 196_000);
}

#[test]
fn stale_decorative_reasoning_does_not_replace_newer_catalog_levels() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, _receiver) = bounded::<TuiEvent>(4);
    let mut app = test_app(&temp, sender);
    let mut ui_state = state::MissionControlState {
        provider: crate::providers::OPENAI_CODEX_PROVIDER.to_string(),
        model: "gpt-5.4".to_string(),
        ..Default::default()
    };
    let fresh_levels = vec![
        crate::thinking::ThinkingLevel::Default,
        crate::thinking::ThinkingLevel::Low,
        crate::thinking::ThinkingLevel::Medium,
        crate::thinking::ThinkingLevel::High,
        crate::thinking::ThinkingLevel::XHigh,
        crate::thinking::ThinkingLevel::Max,
    ];
    let mut fresh_entry = crate::model_catalog::ModelCatalogEntry::new_codex("gpt-5.4");
    fresh_entry.reasoning_efforts = Some(fresh_levels.clone());
    let catalog = crate::model_catalog::CatalogForUi {
        entries: vec![fresh_entry],
        stale: false,
        notice: None,
    };
    let mut drain_result = DrainResult::default();
    drain_result.model_catalog_loaded.push((1, Ok(catalog), 5));

    assert!(app.handle_model_catalog_drain(&mut ui_state, &drain_result));
    assert_eq!(ui_state.thinking_levels, fresh_levels);

    let mut loaded = loaded_decorative(&temp);
    loaded.model = "gpt-5.4".to_string();
    loaded.thinking_levels = crate::thinking::ThinkingLevel::EFFORT_GENERIC.to_vec();
    drain_result.startup_decorative_loaded.push((1, Ok(loaded)));
    let mut autocomplete_candidates = Vec::new();

    assert!(app.handle_startup_drain(
        &mut ui_state,
        &mut drain_result,
        &mut autocomplete_candidates,
    ));
    assert_eq!(ui_state.thinking_levels, fresh_levels);
}

#[test]
fn critical_readiness_allows_queued_prompt_while_decorative_worker_is_blocked() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, receiver) = bounded::<TuiEvent>(4);
    let mut app = test_app(&temp, sender);
    app.startup_readiness = StartupReadiness::Loading;
    app.pending_startup_prompt = Some(PendingStartupPrompt {
        prompt: "queued prompt".to_string(),
        painted: true,
        initial_candidate: false,
    });

    let (release_sender, release_receiver) = bounded(1);
    let decorative_started = Arc::new(AtomicBool::new(false));
    let decorative_finished = Arc::new(AtomicBool::new(false));
    let started = Arc::clone(&decorative_started);
    let finished = Arc::clone(&decorative_finished);
    app.startup_decorative_worker = Some(thread::spawn(move || {
        started.store(true, Ordering::SeqCst);
        let _ = release_receiver.recv();
        finished.store(true, Ordering::SeqCst);
    }));
    while !decorative_started.load(Ordering::SeqCst) {
        thread::yield_now();
    }

    let mut ui_state = state::MissionControlState {
        pending_startup_critical_request_id: Some(1),
        ..Default::default()
    };
    let mut drain_result = DrainResult::default();
    drain_result
        .startup_critical_loaded
        .push((1, Ok(test_startup_critical())));
    let mut autocomplete_candidates = Vec::new();

    assert!(app.handle_startup_drain(
        &mut ui_state,
        &mut drain_result,
        &mut autocomplete_candidates,
    ));
    assert_eq!(app.startup_readiness, StartupReadiness::Ready);
    assert_eq!(ui_state.status, "Mission Control ready");
    assert!(!decorative_finished.load(Ordering::SeqCst));

    let (_input_sender, input_receiver) = bounded::<TerminalInputEvent>(1);
    let mut pending_input_events = VecDeque::new();
    complete_initial_prompt_flush(&mut app);
    assert!(matches!(
        app.submit_initial_prompt_if_ready(
            &mut ui_state,
            &receiver,
            test_area(),
            &input_receiver,
            &mut pending_input_events,
        )
        .unwrap(),
        Some(actions::AppControlFlow::Continue)
    ));
    assert!(app.active_run);
    assert!(app.worker.is_some());
    assert!(app.pending_startup_prompt.is_none());

    app.cleanup_after_run().unwrap();
    release_sender.send(()).unwrap();
    while !decorative_finished.load(Ordering::SeqCst) {
        thread::yield_now();
    }
}

#[test]
fn finished_critical_worker_with_sent_event_is_not_false_failure() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, _receiver) = bounded::<TuiEvent>(4);
    let mut app = test_app(&temp, sender);
    app.startup_readiness = StartupReadiness::Loading;
    let worker = thread::spawn(|| {});
    while !worker.is_finished() {
        thread::yield_now();
    }
    app.startup_critical_worker = Some(worker);
    app.startup_critical_event_sent
        .store(true, Ordering::SeqCst);
    let mut ui_state = state::MissionControlState::default();

    app.check_startup_worker_health(&mut ui_state);

    assert_eq!(app.startup_readiness, StartupReadiness::Loading);
    assert!(app.startup_failure.is_none());
    assert!(app.startup_critical_worker.is_some());
    app.cleanup_after_run().unwrap();
    assert!(app.startup_critical_worker.is_none());
}

#[test]
fn finished_critical_worker_without_sent_event_fails_startup() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, _receiver) = bounded::<TuiEvent>(4);
    let mut app = test_app(&temp, sender);
    app.startup_readiness = StartupReadiness::Loading;
    let worker = thread::spawn(|| {});
    while !worker.is_finished() {
        thread::yield_now();
    }
    app.startup_critical_worker = Some(worker);
    let mut ui_state = state::MissionControlState::default();

    app.check_startup_worker_health(&mut ui_state);

    assert_eq!(app.startup_readiness, StartupReadiness::Failed);
    assert!(
        app.startup_failure
            .as_deref()
            .is_some_and(|failure| failure.contains("without publishing"))
    );
    assert!(app.startup_critical_worker.is_some());
    app.cleanup_after_run().unwrap();
    assert!(app.startup_critical_worker.is_none());
}

#[test]
fn critical_startup_classifies_enabled_and_disabled_profile_diagnostics() {
    let temp = tempfile::TempDir::new().unwrap();
    let paths = test_paths(temp.path());
    std::fs::create_dir_all(&paths.subagents).unwrap();
    std::fs::write(paths.subagents.join("broken.md"), "not a profile").unwrap();

    let error = load_startup_critical_data(
        crate::config::Settings::default(),
        SkillDiscovery::default(),
        paths.clone(),
        &crate::cancellation::AgentCancellation::default(),
    )
    .unwrap_err()
    .to_string();
    assert!(
        error.contains("enabled subagent profile 'broken'"),
        "{error}"
    );

    let mut settings = crate::config::Settings::default();
    settings.subagents.disabled.push("broken".to_string());
    std::fs::create_dir_all(&paths.primary_agents).unwrap();
    std::fs::write(paths.primary_agents.join("unused.md"), "not a profile").unwrap();
    let loaded = load_startup_critical_data(
        settings,
        SkillDiscovery::default(),
        paths,
        &crate::cancellation::AgentCancellation::default(),
    )
    .unwrap();
    assert_eq!(loaded.subagent_profile_discovery.diagnostics.len(), 1);
    assert_eq!(loaded.primary_agent_discovery.diagnostics.len(), 1);
}

#[test]
fn startup_loaded_applies_custom_subagent_card_rows() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, _receiver) = bounded::<TuiEvent>(4);
    let mut app = test_app(&temp, sender);
    let mut loaded = test_startup_critical();
    loaded.subagent_card_rows = 12;
    let mut ui_state = state::MissionControlState {
        pending_startup_critical_request_id: Some(1),
        status: "starting Mission Control…".to_string(),
        ..Default::default()
    };
    let mut autocomplete_candidates = Vec::new();
    let mut result = DrainResult::default();

    apply_control_event_to_state(
        &mut ui_state,
        TuiEvent::StartupCriticalLoaded {
            request_id: 1,
            result: Box::new(Ok(loaded)),
        },
        &mut result,
    );
    assert!(app.handle_startup_drain(&mut ui_state, &mut result, &mut autocomplete_candidates));
    assert_eq!(ui_state.subagent_card_rows, 12);
    assert_eq!(ui_state.subagent_card_rows(), 12);
}

#[test]
fn startup_loaded_preserves_user_prompt_focus_and_modal_state() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, _receiver) = bounded::<TuiEvent>(4);
    let mut app = test_app(&temp, sender);
    let mut ui_state = state::MissionControlState {
        pending_startup_critical_request_id: Some(1),
        prompt_editor: state::PromptEditor::new("typed before load", 5),
        focus_pane: state::TuiFocusPane::Transcript,
        ..Default::default()
    };
    ui_state.open_connect_provider(Vec::new(), None);
    ui_state.start_connect_custom_configuration();
    let mut autocomplete_candidates = Vec::new();
    let mut result = DrainResult::default();

    apply_control_event_to_state(
        &mut ui_state,
        TuiEvent::StartupCriticalLoaded {
            request_id: 1,
            result: Box::new(Ok(test_startup_critical())),
        },
        &mut result,
    );
    app.handle_startup_drain(&mut ui_state, &mut result, &mut autocomplete_candidates);

    assert_eq!(ui_state.prompt_plain_text(), "typed before load");
    assert_eq!(ui_state.prompt_cursor(), 5);
    assert_eq!(ui_state.focus_pane, state::TuiFocusPane::Transcript);
    assert!(ui_state.modals.connect_provider.is_some());
    assert!(ui_state.running_prompt.is_none());
}

#[test]
fn initial_state_draws_before_startup_loaded_event_arrives() {
    let backend = ratatui::backend::TestBackend::new(80, 24);
    let mut terminal = ratatui::Terminal::new(backend).unwrap();
    let mut ui_state = state::MissionControlState {
        provider: "openai".to_string(),
        model: "test-model".to_string(),
        focus_pane: state::TuiFocusPane::Prompt,
        status: "starting Mission Control…".to_string(),
        ..Default::default()
    };

    draw_initial_frame(&mut terminal, &mut ui_state).unwrap();

    assert_eq!(ui_state.status, "starting Mission Control…");
}

#[test]
fn initial_prompt_normal_queues_during_loading() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, receiver) = bounded::<TuiEvent>(4);
    let (_input_sender, input_receiver) = bounded::<TerminalInputEvent>(4);
    let mut pending_input_events = VecDeque::new();
    let mut app = test_app(&temp, sender);
    app.startup_readiness = StartupReadiness::Loading;
    app.pending_initial_prompt = Some("initial".to_string());
    let mut ui_state = state::MissionControlState {
        prompt_editor: state::PromptEditor::new("initial", "initial".len()),
        ..Default::default()
    };

    assert!(matches!(
        app.submit_initial_prompt_if_ready(
            &mut ui_state,
            &receiver,
            test_area(),
            &input_receiver,
            &mut pending_input_events,
        )
        .unwrap(),
        Some(actions::AppControlFlow::Continue)
    ));
    assert!(ui_state.prompt_plain_text().is_empty());
    assert_eq!(app.pending_initial_prompt, None);
    assert!(app.pending_startup_prompt.as_ref().is_some_and(|pending| {
        pending.prompt == "initial" && !pending.initial_candidate && !pending.painted
    }));

    app.startup_readiness = StartupReadiness::Ready;
    complete_initial_prompt_flush(&mut app);
    ui_state.set_prompt_text("edited", "edited".len());
    assert!(
        app.submit_initial_prompt_if_ready(
            &mut ui_state,
            &receiver,
            test_area(),
            &input_receiver,
            &mut pending_input_events,
        )
        .unwrap()
        .is_none()
    );
    assert!(app.pending_startup_prompt.is_some());
    assert!(app.worker.is_none());
}

#[test]
fn initial_prompt_prefills_at_unicode_safe_end() {
    let prompt = "Review café 🦀";
    let (input, cursor) = initial_prompt_text_and_cursor(Some(prompt));

    assert_eq!(input, prompt);
    assert_eq!(cursor, prompt.len());
    assert!(input.is_char_boundary(cursor));

    let state = state::MissionControlState {
        prompt_editor: state::PromptEditor::new_with_visibility(&input, cursor, true),
        focus_pane: state::TuiFocusPane::Prompt,
        ..Default::default()
    };
    assert_eq!(state.prompt_plain_text(), prompt);
    assert_eq!(state.prompt_cursor(), cursor);
}

#[test]
fn initial_help_prompt_is_immediate_while_loading() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, receiver) = bounded::<TuiEvent>(4);
    let (_input_sender, input_receiver) = bounded::<TerminalInputEvent>(4);
    let mut pending_input_events = VecDeque::new();
    let mut app = test_app(&temp, sender);
    app.startup_readiness = StartupReadiness::Loading;
    app.pending_initial_prompt = Some("/help".to_string());
    let mut ui_state = state::MissionControlState {
        prompt_editor: state::PromptEditor::new_with_visibility("/help", "/help".len(), true),
        focus_pane: state::TuiFocusPane::Prompt,
        ..Default::default()
    };

    assert!(matches!(
        app.submit_initial_prompt_if_ready(
            &mut ui_state,
            &receiver,
            test_area(),
            &input_receiver,
            &mut pending_input_events,
        )
        .unwrap(),
        Some(actions::AppControlFlow::Continue)
    ));
    assert_eq!(ui_state.prompt_plain_text(), "");
    assert_eq!(ui_state.prompt_cursor(), 0);
    assert!(ui_state.show_help);
    assert!(app.pending_initial_prompt.is_none());

    assert!(
        app.submit_initial_prompt_if_ready(
            &mut ui_state,
            &receiver,
            test_area(),
            &input_receiver,
            &mut pending_input_events,
        )
        .unwrap()
        .is_none()
    );
    assert_eq!(ui_state.prompt_plain_text(), "");
    assert!(ui_state.show_help);
}

#[test]
fn initial_quit_prompt_is_immediate_while_loading() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, receiver) = bounded::<TuiEvent>(4);
    let (_input_sender, input_receiver) = bounded::<TerminalInputEvent>(4);
    let mut pending_input_events = VecDeque::new();
    let mut app = test_app(&temp, sender);
    app.startup_readiness = StartupReadiness::Loading;
    app.pending_initial_prompt = Some("/quit".to_string());
    let mut ui_state = state::MissionControlState {
        prompt_editor: state::PromptEditor::new_with_visibility("/quit", "/quit".len(), true),
        focus_pane: state::TuiFocusPane::Prompt,
        ..Default::default()
    };

    assert!(matches!(
        app.submit_initial_prompt_if_ready(
            &mut ui_state,
            &receiver,
            test_area(),
            &input_receiver,
            &mut pending_input_events,
        )
        .unwrap(),
        Some(actions::AppControlFlow::Exit)
    ));
    assert!(ui_state.prompt_plain_text().is_empty());
    assert!(app.worker.is_none());
}

#[test]
fn initial_other_slash_prompt_is_blocked_and_preserved_while_loading() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, receiver) = bounded::<TuiEvent>(4);
    let (_input_sender, input_receiver) = bounded::<TerminalInputEvent>(4);
    let mut pending_input_events = VecDeque::new();
    let mut app = test_app(&temp, sender);
    app.startup_readiness = StartupReadiness::Loading;
    app.pending_initial_prompt = Some("/login".to_string());
    let mut ui_state = state::MissionControlState {
        prompt_editor: state::PromptEditor::new("/login", "/login".len()),
        focus_pane: state::TuiFocusPane::Prompt,
        ..Default::default()
    };

    assert!(matches!(
        app.submit_initial_prompt_if_ready(
            &mut ui_state,
            &receiver,
            test_area(),
            &input_receiver,
            &mut pending_input_events,
        )
        .unwrap(),
        Some(actions::AppControlFlow::Continue)
    ));
    assert_eq!(ui_state.prompt_plain_text(), "/login");
    assert_eq!(app.pending_initial_prompt, None);
    assert!(app.pending_startup_prompt.is_none());
    assert_eq!(
        ui_state.status,
        "startup policy still loading; prompt execution disabled"
    );
    assert!(app.worker.is_none());
    assert!(!app.active_run);
}

#[test]
fn disconnected_startup_prompt_fence_is_fatal_without_clearing_or_launching() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, receiver) = bounded::<TuiEvent>(4);
    let (_input_sender, input_receiver) = bounded::<TerminalInputEvent>(4);
    let mut pending_input_events = VecDeque::new();
    let mut app = test_app(&temp, sender);
    app.pending_startup_prompt = Some(PendingStartupPrompt {
        prompt: "queued".to_string(),
        painted: true,
        initial_candidate: false,
    });
    let (ack_sender, ack_receiver) = bounded(1);
    drop(ack_sender);
    app.initial_prompt_flush_ack = Some(ack_receiver);
    let mut ui_state = state::MissionControlState {
        prompt_editor: state::PromptEditor::new("draft", 5),
        focus_pane: state::TuiFocusPane::Prompt,
        ..Default::default()
    };

    let error = match app.submit_initial_prompt_if_ready(
        &mut ui_state,
        &receiver,
        test_area(),
        &input_receiver,
        &mut pending_input_events,
    ) {
        Ok(_) => panic!("a disconnected startup fence must fail"),
        Err(error) => error.to_string(),
    };

    assert!(
        error.contains("terminal input reader disconnected"),
        "{error}"
    );
    assert!(app.pending_startup_prompt.as_ref().is_some_and(|pending| {
        pending.prompt == "queued" && pending.painted && !pending.initial_candidate
    }));
    assert_eq!(ui_state.prompt_plain_text(), "draft");
    assert!(!app.active_run);
    assert!(app.worker.is_none());
}

#[test]
fn critical_startup_failure_clears_initial_prompt_and_blocks_auto_submit() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, receiver) = bounded::<TuiEvent>(4);
    let (_input_sender, input_receiver) = bounded::<TerminalInputEvent>(4);
    let mut pending_input_events = VecDeque::new();
    let mut app = test_app(&temp, sender);
    app.startup_readiness = StartupReadiness::Loading;
    app.pending_initial_prompt = Some("initial".to_string());
    let error = load_startup_critical_data(
        crate::config::Settings {
            selected_primary_agent: Some("missing".to_string()),
            ..Default::default()
        },
        app.discovered_skills.clone(),
        app.config.paths.clone(),
        &crate::cancellation::AgentCancellation::default(),
    )
    .unwrap_err()
    .to_string();
    let mut ui_state = state::MissionControlState {
        prompt_editor: state::PromptEditor::new_with_visibility("initial", "initial".len(), true),
        focus_pane: state::TuiFocusPane::Prompt,
        ..Default::default()
    };
    let mut drain_result = DrainResult::default();
    drain_result.startup_critical_loaded.push((1, Err(error)));
    let mut autocomplete_candidates = Vec::new();

    assert!(app.handle_startup_drain(
        &mut ui_state,
        &mut drain_result,
        &mut autocomplete_candidates,
    ));
    assert_eq!(app.startup_readiness, StartupReadiness::Failed);
    assert!(ui_state.prompt_plain_text().is_empty());
    assert!(app.pending_initial_prompt.is_none());
    assert!(
        app.submit_initial_prompt_if_ready(
            &mut ui_state,
            &receiver,
            test_area(),
            &input_receiver,
            &mut pending_input_events,
        )
        .unwrap()
        .is_none()
    );
    assert!(ui_state.prompt_plain_text().is_empty());
    assert!(ui_state.running_prompt.is_none());
}

#[test]
fn initial_prompt_edit_before_startup_cancels_auto_submit() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, receiver) = bounded::<TuiEvent>(4);
    let (_input_sender, input_receiver) = bounded::<TerminalInputEvent>(4);
    let mut pending_input_events = VecDeque::new();
    let mut app = test_app(&temp, sender);
    app.pending_initial_prompt = Some("initial".to_string());
    let mut ui_state = state::MissionControlState {
        prompt_editor: state::PromptEditor::new_with_visibility("initial", "initial".len(), true),
        focus_pane: state::TuiFocusPane::Prompt,
        ..Default::default()
    };
    let prompt_revision_before = ui_state.prompt_content_revision();
    let action = input::test_support::handle_key(
        crossterm::event::KeyEvent::new(
            crossterm::event::KeyCode::Char('!'),
            crossterm::event::KeyModifiers::NONE,
        ),
        &mut ui_state,
    );
    app.mark_initial_prompt_input(
        ui_state.prompt_content_revision() != prompt_revision_before,
        Some(&action),
        &mut ui_state,
    );

    assert_eq!(ui_state.prompt_plain_text(), "initial!");
    assert!(
        app.submit_initial_prompt_if_ready(
            &mut ui_state,
            &receiver,
            test_area(),
            &input_receiver,
            &mut pending_input_events,
        )
        .unwrap()
        .is_none()
    );
    assert!(app.pending_initial_prompt.is_none());
    assert_eq!(ui_state.prompt_plain_text(), "initial!");
    assert!(ui_state.running_prompt.is_none());
}

#[test]
fn initial_prompt_clear_before_startup_cancels_auto_submit() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, receiver) = bounded::<TuiEvent>(4);
    let (_input_sender, input_receiver) = bounded::<TerminalInputEvent>(4);
    let mut pending_input_events = VecDeque::new();
    let mut app = test_app(&temp, sender);
    app.pending_initial_prompt = Some("initial".to_string());
    let mut ui_state = state::MissionControlState {
        prompt_editor: state::PromptEditor::new_with_visibility("initial", "initial".len(), true),
        focus_pane: state::TuiFocusPane::Prompt,
        ..Default::default()
    };
    let prompt_revision_before = ui_state.prompt_content_revision();
    let action = input::test_support::handle_key(
        crossterm::event::KeyEvent::new(
            crossterm::event::KeyCode::Char('c'),
            crossterm::event::KeyModifiers::CONTROL,
        ),
        &mut ui_state,
    );
    app.mark_initial_prompt_input(
        ui_state.prompt_content_revision() != prompt_revision_before,
        Some(&action),
        &mut ui_state,
    );

    assert!(ui_state.prompt_plain_text().is_empty());
    assert!(
        app.submit_initial_prompt_if_ready(
            &mut ui_state,
            &receiver,
            test_area(),
            &input_receiver,
            &mut pending_input_events,
        )
        .unwrap()
        .is_none()
    );
    assert!(app.pending_initial_prompt.is_none());
    assert!(ui_state.prompt_plain_text().is_empty());
    assert!(ui_state.running_prompt.is_none());
}

#[test]
fn queued_terminal_edit_wins_startup_boundary() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, receiver) = bounded::<TuiEvent>(4);
    let (input_sender, input_receiver) = bounded::<TerminalInputEvent>(4);
    let mut pending_input_events = VecDeque::new();
    let mut app = test_app(&temp, sender);
    app.pending_initial_prompt = Some("initial".to_string());
    let mut ui_state = state::MissionControlState {
        prompt_editor: state::PromptEditor::new_with_visibility("initial", "initial".len(), true),
        focus_pane: state::TuiFocusPane::Prompt,
        ..Default::default()
    };
    input_sender
        .send(TerminalInputEvent::Event(crossterm::event::Event::Key(
            crossterm::event::KeyEvent::new(
                crossterm::event::KeyCode::Char('x'),
                crossterm::event::KeyModifiers::NONE,
            ),
        )))
        .unwrap();

    complete_initial_prompt_flush(&mut app);
    assert!(
        app.submit_initial_prompt_if_ready(
            &mut ui_state,
            &receiver,
            test_area(),
            &input_receiver,
            &mut pending_input_events,
        )
        .unwrap()
        .is_none()
    );
    assert_eq!(app.pending_initial_prompt.as_deref(), Some("initial"));
    let TerminalInputEvent::Event(crossterm::event::Event::Key(key)) =
        pending_input_events.pop_front().unwrap()
    else {
        panic!("expected queued key event");
    };
    let prompt_revision_before = ui_state.prompt_content_revision();
    let action = input::test_support::handle_key(key, &mut ui_state);
    app.mark_initial_prompt_input(
        ui_state.prompt_content_revision() != prompt_revision_before,
        Some(&action),
        &mut ui_state,
    );

    assert_eq!(ui_state.prompt_plain_text(), "initialx");
    assert!(
        app.submit_initial_prompt_if_ready(
            &mut ui_state,
            &receiver,
            test_area(),
            &input_receiver,
            &mut pending_input_events,
        )
        .unwrap()
        .is_none()
    );
    assert!(app.pending_initial_prompt.is_none());
    assert!(ui_state.running_prompt.is_none());
}

#[test]
fn startup_success_does_not_race_queued_terminal_input() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, receiver) = bounded::<TuiEvent>(4);
    let (input_sender, input_receiver) = bounded::<TerminalInputEvent>(4);
    let mut pending_input_events = VecDeque::new();
    let mut app = test_app(&temp, sender.clone());
    app.startup_readiness = StartupReadiness::Loading;
    app.pending_initial_prompt = Some("initial".to_string());
    let mut ui_state = state::MissionControlState {
        prompt_editor: state::PromptEditor::new_with_visibility("initial", "initial".len(), true),
        focus_pane: state::TuiFocusPane::Prompt,
        pending_startup_critical_request_id: Some(1),
        ..Default::default()
    };
    input_sender
        .send(TerminalInputEvent::Event(crossterm::event::Event::Key(
            crossterm::event::KeyEvent::new(
                crossterm::event::KeyCode::Char('x'),
                crossterm::event::KeyModifiers::NONE,
            ),
        )))
        .unwrap();
    sender
        .send(TuiEvent::StartupCriticalLoaded {
            request_id: 1,
            result: Box::new(Ok(test_startup_critical())),
        })
        .unwrap();

    let mut drain_result = drain_tui_events(&receiver, &mut ui_state);
    let mut autocomplete_candidates = Vec::new();
    assert!(app.handle_startup_drain(
        &mut ui_state,
        &mut drain_result,
        &mut autocomplete_candidates,
    ));
    assert_eq!(app.startup_readiness, StartupReadiness::Ready);
    complete_initial_prompt_flush(&mut app);
    assert!(
        app.submit_initial_prompt_if_ready(
            &mut ui_state,
            &receiver,
            test_area(),
            &input_receiver,
            &mut pending_input_events,
        )
        .unwrap()
        .is_none()
    );
    assert_eq!(app.pending_initial_prompt.as_deref(), Some("initial"));
    assert!(ui_state.running_prompt.is_none());
}

#[test]
fn startup_input_fence_moves_one_event_per_turn_and_defers_launch() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, receiver) = bounded::<TuiEvent>(4);
    let (input_sender, input_receiver) = bounded::<TerminalInputEvent>(4);
    let mut pending_input_events = VecDeque::new();
    let mut app = test_app(&temp, sender);
    app.startup_readiness = StartupReadiness::Loading;
    let mut ui_state = state::MissionControlState::default();

    app.submit("queued".to_string(), &mut ui_state, &receiver, test_area());
    app.mark_pending_startup_prompt_painted();
    app.startup_readiness = StartupReadiness::Ready;

    for _ in 0..3 {
        input_sender
            .send(TerminalInputEvent::Event(crossterm::event::Event::Resize(
                100, 30,
            )))
            .unwrap();
    }

    for remaining in [2, 1, 0] {
        complete_initial_prompt_flush(&mut app);
        assert!(
            app.submit_initial_prompt_if_ready(
                &mut ui_state,
                &receiver,
                test_area(),
                &input_receiver,
                &mut pending_input_events,
            )
            .unwrap()
            .is_none()
        );
        assert_eq!(pending_input_events.len(), 1);
        assert_eq!(input_receiver.len(), remaining);
        assert!(app.pending_startup_prompt.is_some());
        assert!(app.worker.is_none());
        pending_input_events.pop_front();
    }

    assert!(pending_input_events.is_empty());
    complete_initial_prompt_flush(&mut app);
    assert!(matches!(
        app.submit_initial_prompt_if_ready(
            &mut ui_state,
            &receiver,
            test_area(),
            &input_receiver,
            &mut pending_input_events,
        )
        .unwrap(),
        Some(actions::AppControlFlow::Continue)
    ));
    assert!(app.pending_startup_prompt.is_none());
    assert!(app.worker.is_some());
    assert!(
        app.submit_initial_prompt_if_ready(
            &mut ui_state,
            &receiver,
            test_area(),
            &input_receiver,
            &mut pending_input_events,
        )
        .unwrap()
        .is_none()
    );

    app.cleanup_after_run().unwrap();
}

#[test]
fn normal_prompt_is_queued_until_startup_policy_loaded() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, receiver) = bounded::<TuiEvent>(4);
    let mut app = MissionControlApp::new(
        TuiSessionConfig {
            config: EffectiveConfig {
                provider: Some("openai".to_string()),
                model: Some("test-model".to_string()),
                no_color: false,
                file_autocomplete_respects_gitignore: true,
                custom_providers: std::collections::BTreeMap::new(),
                thinking_level: crate::thinking::ThinkingLevel::Default,
                auth: None,
                paths: test_paths(temp.path()),
            },
            settings: crate::config::Settings::default(),
            appearance: crate::appearance::RuntimeAppearance::default(),
            theme_cli_override: false,
            instructions: Vec::new(),
            initial_prompt: None,
            discovered_skills: SkillDiscovery::default(),
            skills: SkillDiscovery::default(),
            commands: CommandRegistry::mvp(),
            manager: SessionManager::new(temp.path().join("sessions")),
            active_session: None,
            resumed_session: false,
            update_restart: false,
            cwd: temp.path().to_path_buf(),
            herdr_reporter: None,
        },
        sender,
    );
    let mut ui_state = state::MissionControlState::default();

    assert!(!app.submit("hello".to_string(), &mut ui_state, &receiver, test_area()));

    assert!(ui_state.prompt_plain_text().is_empty());
    assert_eq!(
        app.pending_startup_prompt
            .as_ref()
            .map(|pending| pending.prompt.as_str()),
        Some("hello")
    );
    assert_eq!(ui_state.status, "Prompt queued — waiting for startup");
    assert!(!app.active_run);
}

#[test]
fn second_startup_enter_rejects_without_mutating_queued_prompt_or_draft() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, receiver) = bounded::<TuiEvent>(4);
    let mut app = test_app(&temp, sender);
    app.startup_readiness = StartupReadiness::Loading;
    let mut ui_state = state::MissionControlState {
        prompt_editor: state::PromptEditor::new("first", 5),
        focus_pane: state::TuiFocusPane::Prompt,
        ..Default::default()
    };

    app.submit("first".to_string(), &mut ui_state, &receiver, test_area());
    app.mark_pending_startup_prompt_painted();
    ui_state.set_prompt_text("draft", 2);

    let action = input::test_support::handle_key(
        crossterm::event::KeyEvent::new(
            crossterm::event::KeyCode::Enter,
            crossterm::event::KeyModifiers::NONE,
        ),
        &mut ui_state,
    );
    assert!(matches!(action, input::InputAction::Submit(_)));
    let mut autocomplete_candidates = Vec::new();
    let mut clipboard = input::clipboard::Osc52Clipboard;
    let mut context = super::super::tests::action_context(
        &receiver,
        &mut autocomplete_candidates,
        &mut clipboard,
    );
    app.apply_input_action(action, &mut ui_state, &mut context);

    assert_eq!(
        app.pending_startup_prompt
            .as_ref()
            .map(|pending| pending.prompt.as_str()),
        Some("first")
    );
    assert_eq!(ui_state.prompt_cursor(), 2);
    assert_eq!(ui_state.status, "startup prompt already queued");
}

#[test]
fn startup_alt_c_cancels_only_the_queued_prompt_and_preserves_draft() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, receiver) = bounded::<TuiEvent>(4);
    let mut app = test_app(&temp, sender);
    app.startup_readiness = StartupReadiness::Loading;
    let mut ui_state = state::MissionControlState {
        prompt_editor: state::PromptEditor::new("draft", 5),
        focus_pane: state::TuiFocusPane::Prompt,
        ..Default::default()
    };
    app.submit("queued".to_string(), &mut ui_state, &receiver, test_area());
    app.mark_pending_startup_prompt_painted();
    ui_state.set_prompt_text("draft", "draft".len());

    let mut autocomplete_candidates = Vec::new();
    let mut clipboard = input::clipboard::Osc52Clipboard;
    let mut context = super::super::tests::action_context(
        &receiver,
        &mut autocomplete_candidates,
        &mut clipboard,
    );
    app.apply_input_action(
        input::InputAction::CancelStartupPrompt,
        &mut ui_state,
        &mut context,
    );

    assert!(app.pending_startup_prompt.is_none());
    assert_eq!(ui_state.prompt_plain_text(), "draft");
    assert_eq!(ui_state.status, "startup prompt cancelled");
    assert!(ui_state.transcript.is_empty());
}

#[test]
fn startup_slash_commands_are_blocked_without_entering_the_queue() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, receiver) = bounded::<TuiEvent>(4);
    let mut app = test_app(&temp, sender);
    app.startup_readiness = StartupReadiness::Loading;
    let mut ui_state = state::MissionControlState {
        prompt_editor: state::PromptEditor::new("/login", 6),
        focus_pane: state::TuiFocusPane::Prompt,
        ..Default::default()
    };

    app.submit("/login".to_string(), &mut ui_state, &receiver, test_area());

    assert!(app.pending_startup_prompt.is_none());
    assert_eq!(ui_state.prompt_plain_text(), "/login");
    assert_eq!(
        ui_state.status,
        "startup policy still loading; prompt execution disabled"
    );
    assert!(ui_state.transcript.is_empty());
}

#[test]
fn queued_prompt_waits_for_paint_and_flush_then_launches_once() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, receiver) = bounded::<TuiEvent>(4);
    let (_input_sender, input_receiver) = bounded::<TerminalInputEvent>(4);
    let mut pending_input_events = VecDeque::new();
    let mut app = test_app(&temp, sender);
    app.startup_readiness = StartupReadiness::Loading;
    let mut ui_state = state::MissionControlState {
        prompt_editor: state::PromptEditor::new("queued", 6),
        focus_pane: state::TuiFocusPane::Prompt,
        ..Default::default()
    };
    app.submit("queued".to_string(), &mut ui_state, &receiver, test_area());
    app.startup_readiness = StartupReadiness::Ready;
    complete_initial_prompt_flush(&mut app);

    assert!(
        app.submit_initial_prompt_if_ready(
            &mut ui_state,
            &receiver,
            test_area(),
            &input_receiver,
            &mut pending_input_events,
        )
        .unwrap()
        .is_none()
    );
    assert!(app.pending_startup_prompt.is_some());

    app.mark_pending_startup_prompt_painted();
    assert!(matches!(
        app.submit_initial_prompt_if_ready(
            &mut ui_state,
            &receiver,
            test_area(),
            &input_receiver,
            &mut pending_input_events,
        )
        .unwrap(),
        Some(actions::AppControlFlow::Continue)
    ));
    assert!(app.worker.is_some());
    assert!(app.active_run);
    assert!(
        app.submit_initial_prompt_if_ready(
            &mut ui_state,
            &receiver,
            test_area(),
            &input_receiver,
            &mut pending_input_events,
        )
        .unwrap()
        .is_none()
    );
    while app
        .worker
        .as_ref()
        .is_some_and(|worker| !worker.handle.is_finished())
    {
        std::thread::yield_now();
    }
    assert!(drain_tui_events(&receiver, &mut ui_state).run_finished);
    assert!(app.finish_worker_if_ready(&mut ui_state));
    assert!(app.worker.is_none());
    assert!(!app.active_run);
    assert!(ui_state.status.starts_with("provider not configured for '"));
}

#[test]
fn launching_queued_prompt_preserves_a_draft_typed_after_capture() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, receiver) = bounded::<TuiEvent>(4);
    let (_input_sender, input_receiver) = bounded::<TerminalInputEvent>(4);
    let mut pending_input_events = VecDeque::new();
    let mut app = test_app(&temp, sender);
    app.startup_readiness = StartupReadiness::Loading;
    let mut ui_state = state::MissionControlState {
        prompt_editor: state::PromptEditor::new("queued", 6),
        focus_pane: state::TuiFocusPane::Prompt,
        ..Default::default()
    };
    app.submit("queued".to_string(), &mut ui_state, &receiver, test_area());
    app.mark_pending_startup_prompt_painted();
    ui_state.set_prompt_text("new draft", "new draft".len());
    app.startup_readiness = StartupReadiness::Ready;
    complete_initial_prompt_flush(&mut app);

    assert!(matches!(
        app.submit_initial_prompt_if_ready(
            &mut ui_state,
            &receiver,
            test_area(),
            &input_receiver,
            &mut pending_input_events,
        )
        .unwrap(),
        Some(actions::AppControlFlow::Continue)
    ));
    assert!(app.worker.is_some());
    assert!(app.active_run);
    while app
        .worker
        .as_ref()
        .is_some_and(|worker| !worker.handle.is_finished())
    {
        std::thread::yield_now();
    }
    assert!(drain_tui_events(&receiver, &mut ui_state).run_finished);
    assert!(app.finish_worker_if_ready(&mut ui_state));
    assert_eq!(ui_state.prompt_plain_text(), "new draft");
    assert!(ui_state.running_prompt.is_none());
}

#[test]
fn initial_prompt_manual_enter_converts_candidate_without_duplicate_launch() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, receiver) = bounded::<TuiEvent>(4);
    let (_input_sender, input_receiver) = bounded::<TerminalInputEvent>(4);
    let mut pending_input_events = VecDeque::new();
    let mut app = test_app(&temp, sender);
    app.pending_initial_prompt = Some("initial".to_string());
    app.startup_readiness = StartupReadiness::Loading;
    let mut ui_state = state::MissionControlState {
        prompt_editor: state::PromptEditor::new("initial", 7),
        focus_pane: state::TuiFocusPane::Prompt,
        ..Default::default()
    };

    app.submit("initial".to_string(), &mut ui_state, &receiver, test_area());
    assert_eq!(app.pending_initial_prompt, None);
    assert!(
        app.pending_startup_prompt
            .as_ref()
            .is_some_and(|pending| { pending.prompt == "initial" && !pending.initial_candidate })
    );

    app.startup_readiness = StartupReadiness::Ready;
    app.mark_pending_startup_prompt_painted();
    complete_initial_prompt_flush(&mut app);
    assert!(matches!(
        app.submit_initial_prompt_if_ready(
            &mut ui_state,
            &receiver,
            test_area(),
            &input_receiver,
            &mut pending_input_events,
        )
        .unwrap(),
        Some(actions::AppControlFlow::Continue)
    ));
    assert!(app.pending_startup_prompt.is_none());
}
#[test]
fn cleanup_detaches_blocked_decorative_worker_within_bound() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, _receiver) = bounded::<TuiEvent>(4);
    let mut app = test_app(&temp, sender);
    let (release_sender, release_receiver) = bounded(1);
    let started = Arc::new(AtomicBool::new(false));
    let finished = Arc::new(AtomicBool::new(false));
    let worker_started = Arc::clone(&started);
    let worker_finished = Arc::clone(&finished);
    app.startup_decorative_worker = Some(thread::spawn(move || {
        worker_started.store(true, Ordering::SeqCst);
        let _ = release_receiver.recv();
        worker_finished.store(true, Ordering::SeqCst);
    }));
    while !started.load(Ordering::SeqCst) {
        thread::yield_now();
    }

    let cleanup_started = Instant::now();
    app.cleanup_after_run().unwrap();
    assert!(
        cleanup_started.elapsed()
            < DECORATIVE_STARTUP_JOIN_GRACE_PERIOD + Duration::from_millis(250),
        "decorative cleanup exceeded its bounded grace period"
    );
    assert!(!finished.load(Ordering::SeqCst));
    assert!(app.startup_decorative_worker.is_none());

    release_sender.send(()).unwrap();
    while !finished.load(Ordering::SeqCst) {
        thread::yield_now();
    }
}

#[test]
fn cleanup_detaches_critical_worker_after_bounded_grace_and_reports_error() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, _receiver) = bounded::<TuiEvent>(4);
    let mut app = test_app(&temp, sender);
    let release = Arc::new(AtomicBool::new(false));
    let started = Arc::new(AtomicBool::new(false));
    let finished = Arc::new(AtomicBool::new(false));
    let worker_release = Arc::clone(&release);
    let worker_started = Arc::clone(&started);
    let worker_finished = Arc::clone(&finished);
    app.startup_critical_worker = Some(thread::spawn(move || {
        worker_started.store(true, Ordering::SeqCst);
        while !worker_release.load(Ordering::SeqCst) {
            thread::yield_now();
        }
        worker_finished.store(true, Ordering::SeqCst);
    }));
    while !started.load(Ordering::SeqCst) {
        thread::yield_now();
    }

    let cleanup_started = Instant::now();
    let error = app.cleanup_after_run().unwrap_err().to_string();

    assert!(
        cleanup_started.elapsed() < WORKER_EXIT_JOIN_TIMEOUT + Duration::from_millis(250),
        "critical cleanup exceeded its bounded grace period"
    );
    assert!(
        error.contains("critical startup worker did not stop"),
        "{error}"
    );
    assert!(error.contains("detached"), "{error}");
    assert!(app.startup_cancel.load(Ordering::SeqCst));
    assert!(app.startup_critical_worker.is_none());

    assert!(!finished.load(Ordering::SeqCst));

    release.store(true, Ordering::SeqCst);
    while !finished.load(Ordering::SeqCst) {
        thread::yield_now();
    }
}

#[test]
fn cleanup_detaches_provider_worker_after_bounded_grace_and_reports_error() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, _receiver) = bounded::<TuiEvent>(4);
    let mut app = test_app(&temp, sender);
    let release = Arc::new(AtomicBool::new(false));
    let started = Arc::new(AtomicBool::new(false));
    let finished = Arc::new(AtomicBool::new(false));
    let provider_cancel = Arc::new(AtomicBool::new(false));
    let worker_release = Arc::clone(&release);
    let worker_started = Arc::clone(&started);
    let worker_finished = Arc::clone(&finished);
    app.active_run = true;
    app.worker = Some(WorkerState {
        handle: thread::spawn(move || {
            worker_started.store(true, Ordering::SeqCst);
            while !worker_release.load(Ordering::SeqCst) {
                thread::yield_now();
            }
            worker_finished.store(true, Ordering::SeqCst);
        }),
        cancel: Arc::clone(&provider_cancel),
        login_manual: None,
        outcome: Arc::new(WorkerOutcomeState::default()),
        outcome_reconciled: false,
        shutdown_policy: WorkerShutdownPolicy::Cancel,
        steering: crate::agent::steering::AgentSteering::default(),
        accepts_steering: true,
    });
    while !started.load(Ordering::SeqCst) {
        thread::yield_now();
    }

    let cleanup_started = Instant::now();
    let error = app.cleanup_after_run().unwrap_err().to_string();

    assert!(
        cleanup_started.elapsed() < WORKER_EXIT_JOIN_TIMEOUT + Duration::from_millis(250),
        "provider cleanup exceeded its bounded grace period"
    );
    assert!(error.contains("provider worker did not stop"), "{error}");
    assert!(error.contains("detached"), "{error}");
    assert!(provider_cancel.load(Ordering::SeqCst));
    assert!(app.worker.is_none());
    assert!(!app.active_run);

    assert!(!finished.load(Ordering::SeqCst));

    release.store(true, Ordering::SeqCst);
    while !finished.load(Ordering::SeqCst) {
        thread::yield_now();
    }
}

#[test]
fn loading_queued_prompt_input_reader_disconnect_is_fatal_before_cleanup() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, _receiver) = bounded::<TuiEvent>(4);
    let mut app = test_app(&temp, sender);
    app.startup_readiness = StartupReadiness::Loading;
    app.pending_startup_prompt = Some(PendingStartupPrompt {
        prompt: "queued prompt".to_string(),
        painted: false,
        initial_candidate: false,
    });

    let lifecycle = Arc::new(std::sync::Mutex::new(Vec::new()));
    let run_lifecycle = Arc::clone(&lifecycle);
    let cleanup_lifecycle = Arc::clone(&lifecycle);
    let result = crate::tui::run_with_cleanup(
        &mut app,
        |app| {
            let _terminal_guard =
                crate::tui::terminal::test_guard_with_restore_probe(Arc::clone(&run_lifecycle))
                    .unwrap();
            let critical_lifecycle = Arc::clone(&run_lifecycle);
            let critical_cancel = Arc::clone(&app.startup_cancel);
            app.startup_critical_worker = Some(thread::spawn(move || {
                while !critical_cancel.load(Ordering::SeqCst) {
                    thread::yield_now();
                }
                critical_lifecycle
                    .lock()
                    .expect("lifecycle lock should not be poisoned")
                    .push("critical cleanup joined");
            }));

            assert!(app.pending_startup_prompt.is_some());
            assert!(app.worker.is_none());
            assert!(!app.active_run);
            Err(app.input_reader_disconnected_error())
        },
        |app| {
            let terminal_restored = cleanup_lifecycle
                .lock()
                .expect("lifecycle lock should not be poisoned")
                .contains(&"terminal restored");
            assert!(
                terminal_restored,
                "cleanup must run after the terminal is restored"
            );
            cleanup_lifecycle
                .lock()
                .expect("lifecycle lock should not be poisoned")
                .push("cleanup started");
            app.cleanup_after_run()
        },
    );

    let error = result.unwrap_err().to_string();
    assert!(
        error.contains(
            "terminal input reader disconnected while waiting for startup prompt input fence"
        ),
        "unexpected error: {error}"
    );
    assert!(app.pending_startup_prompt.is_some());
    assert!(app.worker.is_none());
    assert!(!app.active_run);
    let lifecycle = lifecycle
        .lock()
        .expect("lifecycle lock should not be poisoned")
        .clone();
    let restored = lifecycle
        .iter()
        .position(|entry| *entry == "terminal restored")
        .expect("fake terminal should be restored");
    let cleanup = lifecycle
        .iter()
        .position(|entry| *entry == "cleanup started")
        .expect("cleanup should start");
    let critical = lifecycle
        .iter()
        .position(|entry| *entry == "critical cleanup joined")
        .expect("critical startup cleanup should join");
    assert!(restored < cleanup);
    assert!(cleanup < critical);
}

#[test]
fn fatal_startup_failure_blocks_queued_prompt_and_restores_before_cleanup_joins() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, receiver) = bounded::<TuiEvent>(4);
    let mut app = test_app(&temp, sender);
    app.startup_readiness = StartupReadiness::Loading;
    app.pending_startup_prompt = Some(PendingStartupPrompt {
        prompt: "queued prompt".to_string(),
        painted: true,
        initial_candidate: false,
    });

    let lifecycle = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let run_lifecycle = std::sync::Arc::clone(&lifecycle);
    let cleanup_lifecycle = std::sync::Arc::clone(&lifecycle);
    let mut ui_state = state::MissionControlState {
        prompt_editor: state::PromptEditor::new("queued prompt", "queued prompt".len()),
        startup_prompt_queued: true,
        pending_startup_critical_request_id: Some(1),
        ..Default::default()
    };
    let mut drain_result = DrainResult::default();
    drain_result
        .startup_critical_loaded
        .push((1, Err("injected critical startup failure".to_string())));
    let mut autocomplete_candidates = Vec::new();

    let result = crate::tui::run_with_cleanup(
        &mut app,
        |app| {
            let _terminal_guard = crate::tui::terminal::test_guard_with_restore_probe(
                std::sync::Arc::clone(&run_lifecycle),
            )
            .unwrap();

            let critical_lifecycle = std::sync::Arc::clone(&run_lifecycle);
            let critical_cancel = Arc::clone(&app.startup_cancel);
            app.startup_critical_worker = Some(thread::spawn(move || {
                while !critical_cancel.load(Ordering::SeqCst) {
                    thread::yield_now();
                }
                critical_lifecycle
                    .lock()
                    .expect("lifecycle lock should not be poisoned")
                    .push("critical cleanup joined");
            }));

            assert!(app.handle_startup_drain(
                &mut ui_state,
                &mut drain_result,
                &mut autocomplete_candidates,
            ));
            assert_eq!(app.startup_readiness, StartupReadiness::Failed);
            assert!(app.pending_startup_prompt.is_none());

            let (_input_sender, input_receiver) = bounded::<TerminalInputEvent>(1);
            let mut pending_input_events = VecDeque::new();
            assert!(
                app.submit_initial_prompt_if_ready(
                    &mut ui_state,
                    &receiver,
                    test_area(),
                    &input_receiver,
                    &mut pending_input_events,
                )
                .unwrap()
                .is_none()
            );
            assert!(app.worker.is_none());
            assert!(!app.active_run);

            let provider_cancel = Arc::new(AtomicBool::new(false));
            let provider_lifecycle = std::sync::Arc::clone(&run_lifecycle);
            let provider_cancel_for_thread = Arc::clone(&provider_cancel);
            app.active_run = true;
            app.worker = Some(WorkerState {
                handle: thread::spawn(move || {
                    while !provider_cancel_for_thread.load(Ordering::SeqCst) {
                        thread::yield_now();
                    }
                    provider_lifecycle
                        .lock()
                        .expect("lifecycle lock should not be poisoned")
                        .push("provider cleanup joined");
                }),
                cancel: provider_cancel,
                login_manual: None,
                outcome: Arc::new(WorkerOutcomeState::default()),
                outcome_reconciled: false,
                shutdown_policy: WorkerShutdownPolicy::Cancel,
                steering: crate::agent::steering::AgentSteering::default(),
                accepts_steering: true,
            });

            Err(anyhow::anyhow!(
                app.startup_failure
                    .clone()
                    .unwrap_or_else(|| "startup failure".to_string())
            ))
        },
        |app| {
            let terminal_restored = cleanup_lifecycle
                .lock()
                .expect("lifecycle lock should not be poisoned")
                .contains(&"terminal restored");
            assert!(
                terminal_restored,
                "cleanup must run after the run closure drops the terminal guard"
            );
            cleanup_lifecycle
                .lock()
                .expect("lifecycle lock should not be poisoned")
                .push("cleanup started");
            app.cleanup_after_run()
        },
    );
    assert_eq!(
        result.unwrap_err().to_string(),
        "Mission Control startup failed: injected critical startup failure"
    );
    let lifecycle = lifecycle
        .lock()
        .expect("lifecycle lock should not be poisoned")
        .clone();
    let restored = lifecycle
        .iter()
        .position(|entry| *entry == "terminal restored")
        .expect("fake terminal should be restored before cleanup");
    let cleanup = lifecycle
        .iter()
        .position(|entry| *entry == "cleanup started")
        .expect("cleanup closure should record its start");
    let critical = lifecycle
        .iter()
        .position(|entry| *entry == "critical cleanup joined")
        .expect("critical startup cleanup should join");
    let provider = lifecycle
        .iter()
        .position(|entry| *entry == "provider cleanup joined")
        .expect("provider cleanup should join");
    assert!(restored < cleanup);
    assert!(cleanup < critical);
    assert!(cleanup < provider);
}

#[test]
fn cleanup_after_run_cancels_and_joins_startup_workers() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, _receiver) = bounded::<TuiEvent>(4);
    let mut app = test_app(&temp, sender);
    let critical_done = Arc::new(AtomicBool::new(false));
    let critical_cancel = Arc::clone(&app.startup_cancel);
    let critical_done_flag = Arc::clone(&critical_done);
    app.startup_critical_worker = Some(thread::spawn(move || {
        while !critical_cancel.load(Ordering::SeqCst) {
            thread::yield_now();
        }
        critical_done_flag.store(true, Ordering::SeqCst);
    }));
    let decorative_done = Arc::new(AtomicBool::new(false));
    let decorative_done_flag = Arc::clone(&decorative_done);
    app.startup_decorative_worker = Some(thread::spawn(move || {
        decorative_done_flag.store(true, Ordering::SeqCst);
    }));

    app.cleanup_after_run().unwrap();

    assert!(app.startup_cancel.load(Ordering::SeqCst));
    assert!(critical_done.load(Ordering::SeqCst));
    assert!(decorative_done.load(Ordering::SeqCst));
    assert!(app.startup_critical_worker.is_none());
    assert!(app.startup_decorative_worker.is_none());
}
