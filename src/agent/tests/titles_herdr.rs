use super::*;

#[test]
fn print_mode_joins_already_finished_title_generation_before_returning() {
    let completed = Arc::new(AtomicBool::new(false));
    let completed_for_thread = Arc::clone(&completed);
    let mut handle = Some(std::thread::spawn(move || {
        completed_for_thread.store(true, Ordering::SeqCst);
    }));
    while !handle.as_ref().unwrap().is_finished() {
        std::thread::yield_now();
    }

    finish_title_generation_for_mode(&mut handle, InvocationMode::Print);

    assert!(completed.load(Ordering::SeqCst));
    assert!(handle.is_none());
}

#[test]
fn print_mode_detaches_active_title_generation_non_blocking() {
    let completed = Arc::new(AtomicBool::new(false));
    let completed_for_thread = Arc::clone(&completed);
    let (sender, receiver) = std::sync::mpsc::channel();
    let mut handle = Some(std::thread::spawn(move || {
        receiver.recv().unwrap();
        completed_for_thread.store(true, Ordering::SeqCst);
    }));

    let started = std::time::Instant::now();
    finish_title_generation_for_mode(&mut handle, InvocationMode::Print);

    assert!(started.elapsed() < std::time::Duration::from_millis(200));
    assert!(!completed.load(Ordering::SeqCst));
    assert!(handle.is_none());
    sender.send(()).unwrap();
    while !completed.load(Ordering::SeqCst) {
        std::thread::yield_now();
    }
}

#[test]
fn print_mode_title_guard_finish_detaches_blocked_thread_non_blocking() {
    let completed = Arc::new(AtomicBool::new(false));
    let completed_for_thread = Arc::clone(&completed);
    let (sender, receiver) = std::sync::mpsc::channel();
    let handle = Some(std::thread::spawn(move || {
        receiver.recv().unwrap();
        completed_for_thread.store(true, Ordering::SeqCst);
    }));
    let mut guard =
        TitleGenerationGuard::new(handle, InvocationMode::Print, AgentCancellation::default());

    let started = std::time::Instant::now();
    guard.finish();

    assert!(started.elapsed() < std::time::Duration::from_millis(200));
    assert!(!completed.load(Ordering::SeqCst));
    sender.send(()).unwrap();
    while !completed.load(Ordering::SeqCst) {
        std::thread::yield_now();
    }
}

#[test]
fn print_mode_title_guard_drop_detaches_blocked_thread_non_blocking() {
    let completed = Arc::new(AtomicBool::new(false));
    let completed_for_thread = Arc::clone(&completed);
    let (sender, receiver) = std::sync::mpsc::channel();
    let handle = Some(std::thread::spawn(move || {
        receiver.recv().unwrap();
        completed_for_thread.store(true, Ordering::SeqCst);
    }));

    let started = std::time::Instant::now();
    {
        let _guard =
            TitleGenerationGuard::new(handle, InvocationMode::Print, AgentCancellation::default());
    }

    assert!(started.elapsed() < std::time::Duration::from_millis(200));
    assert!(!completed.load(Ordering::SeqCst));
    sender.send(()).unwrap();
    while !completed.load(Ordering::SeqCst) {
        std::thread::yield_now();
    }
}

#[test]
fn print_mode_title_guard_skips_join_when_canceled() {
    let completed = Arc::new(AtomicBool::new(false));
    let completed_for_thread = Arc::clone(&completed);
    let cancel = Arc::new(AtomicBool::new(true));
    let (sender, receiver) = std::sync::mpsc::channel();
    let handle = Some(std::thread::spawn(move || {
        receiver.recv().unwrap();
        completed_for_thread.store(true, Ordering::SeqCst);
    }));

    {
        let _guard = TitleGenerationGuard::new(
            handle,
            InvocationMode::Print,
            AgentCancellation::new(cancel),
        );
    }

    assert!(!completed.load(Ordering::SeqCst));
    sender.send(()).unwrap();
    while !completed.load(Ordering::SeqCst) {
        std::thread::yield_now();
    }
}

#[test]
fn non_print_modes_leave_active_title_generation_non_blocking() {
    for mode in [
        InvocationMode::Shell,
        InvocationMode::MissionControl,
        InvocationMode::Subagent,
    ] {
        let completed = Arc::new(AtomicBool::new(false));
        let completed_for_thread = Arc::clone(&completed);
        let (sender, receiver) = std::sync::mpsc::channel();
        let mut handle = Some(std::thread::spawn(move || {
            receiver.recv().unwrap();
            completed_for_thread.store(true, Ordering::SeqCst);
        }));

        let started = std::time::Instant::now();
        finish_title_generation_for_mode(&mut handle, mode);

        assert!(started.elapsed() < std::time::Duration::from_millis(200));
        assert!(!completed.load(Ordering::SeqCst));
        let handle = handle.take().unwrap();
        sender.send(()).unwrap();
        handle.join().unwrap();
    }
}

#[test]
fn non_print_modes_join_already_finished_title_generation() {
    for mode in [
        InvocationMode::Shell,
        InvocationMode::MissionControl,
        InvocationMode::Subagent,
    ] {
        let mut handle = Some(std::thread::spawn(|| {}));
        while !handle.as_ref().unwrap().is_finished() {
            std::thread::yield_now();
        }

        finish_title_generation_for_mode(&mut handle, mode);

        assert!(handle.is_none());
    }
}

#[test]
fn herdr_primary_lifecycle_reports_thinking_tool_done_in_order() {
    let temp = tempfile::TempDir::new().unwrap();
    std::fs::write(temp.path().join("file.txt"), "file text").unwrap();
    let provider = ScriptedProvider::new(vec![read_done("herdr_read"), text_done("done")]);
    let tools = ToolRuntime::new(temp.path()).unwrap();
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
    let (herdr_owner, lines) = crate::herdr::HerdrOwner::new_for_test();
    let reporter = herdr_owner.reporter();

    agent
        .run_print_with_tools_streaming_output_cancellable(
            &provider,
            AgentRunRequest {
                tools: Some(&tools),
                herdr_reporter: Some(reporter),
                ..run_request("read file", temp.path())
            },
        )
        .unwrap();

    assert_eq!(
        herdr_statuses(&lines),
        vec![
            ("working".to_string(), "thinking".to_string()),
            ("working".to_string(), "running read".to_string()),
            ("idle".to_string(), "done".to_string()),
        ]
    );
}

#[test]
fn herdr_subagent_invocation_reports_nothing_even_with_parent_reporter() {
    let temp = tempfile::TempDir::new().unwrap();
    let provider = ScriptedProvider::new(vec![text_done("child done")]);
    let tools = ToolRuntime::new(temp.path()).unwrap();
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
    let (herdr_owner, lines) = crate::herdr::HerdrOwner::new_for_test();
    let reporter = herdr_owner.reporter();

    agent
        .run_print_with_tools_streaming_output_cancellable(
            &provider,
            AgentRunRequest {
                tools: Some(&tools),
                invocation_mode: InvocationMode::Subagent,
                herdr_reporter: Some(reporter),
                ..run_request("child task", temp.path())
            },
        )
        .unwrap();

    assert!(lines.lock().unwrap().is_empty());
}

#[test]
fn herdr_primary_provider_failure_reports_blocked_not_incomplete() {
    let temp = tempfile::TempDir::new().unwrap();
    let provider = FailingProvider { events: Vec::new() };
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
    let (herdr_owner, lines) = crate::herdr::HerdrOwner::new_for_test();

    let error = agent
        .run_print_with_tools_streaming_output_cancellable(
            &provider,
            AgentRunRequest {
                herdr_reporter: Some(herdr_owner.reporter()),
                ..run_request("fail", temp.path())
            },
        )
        .unwrap_err();

    assert_eq!(error.to_string(), "provider broke");
    assert_eq!(
        herdr_statuses(&lines),
        vec![
            ("working".to_string(), "thinking".to_string()),
            ("blocked".to_string(), "needs attention".to_string()),
        ]
    );
}

#[test]
fn herdr_primary_cancellation_before_provider_reports_cancelled() {
    let temp = tempfile::TempDir::new().unwrap();
    let provider = ScriptedProvider::new(vec![text_done("never")]);
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
    let cancel = Arc::new(AtomicBool::new(true));
    let (herdr_owner, lines) = crate::herdr::HerdrOwner::new_for_test();

    let error = agent
        .run_print_with_tools_streaming_output_cancellable(
            &provider,
            AgentRunRequest {
                cancellation: AgentCancellation::new(cancel),
                herdr_reporter: Some(herdr_owner.reporter()),
                ..run_request("cancel", temp.path())
            },
        )
        .unwrap_err();

    assert!(is_run_canceled(&error));
    assert!(provider.requests().is_empty());
    assert_eq!(
        herdr_statuses(&lines),
        vec![
            ("working".to_string(), "thinking".to_string()),
            ("idle".to_string(), "cancelled".to_string()),
        ]
    );
}

#[test]
fn herdr_primary_cancellation_after_provider_stream_reports_cancelled() {
    let temp = tempfile::TempDir::new().unwrap();
    let cancel = Arc::new(AtomicBool::new(false));
    let provider = CancelingProvider::new(Arc::clone(&cancel));
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
    let (herdr_owner, lines) = crate::herdr::HerdrOwner::new_for_test();

    let error = agent
        .run_print_with_tools_streaming_output_cancellable(
            &provider,
            AgentRunRequest {
                cancellation: AgentCancellation::new(cancel),
                herdr_reporter: Some(herdr_owner.reporter()),
                ..run_request("cancel during stream", temp.path())
            },
        )
        .unwrap_err();

    assert!(is_run_canceled(&error));
    assert_eq!(
        herdr_statuses(&lines),
        vec![
            ("working".to_string(), "thinking".to_string()),
            ("idle".to_string(), "cancelled".to_string()),
        ]
    );
}

#[test]
fn herdr_primary_auto_continue_has_no_intermediate_terminal_report() {
    let temp = tempfile::TempDir::new().unwrap();
    let session = crate::sessions::SessionManager::new(temp.path().join("sessions"))
        .create()
        .unwrap();
    let provider = AutoContinueProvider::new(vec![
        AutoContinueStep::TextThenEligibleTimeout("partial "),
        AutoContinueStep::TextThenDone("done"),
    ]);
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
    let (herdr_owner, lines) = crate::herdr::HerdrOwner::new_for_test();

    agent
        .run_print_with_tools_streaming_output_cancellable(
            &provider,
            AgentRunRequest {
                session: Some(&session),
                herdr_reporter: Some(herdr_owner.reporter()),
                ..run_request("recover", temp.path())
            },
        )
        .unwrap();

    assert_eq!(
        herdr_statuses(&lines),
        vec![
            ("working".to_string(), "thinking".to_string()),
            ("idle".to_string(), "done".to_string()),
        ]
    );
}

#[test]
fn herdr_hook_blocked_tool_can_still_finish_done() {
    let temp = tempfile::TempDir::new().unwrap();
    let provider = ScriptedProvider::new(vec![
        vec![write_call("blocked_write", "blocked.txt", "nope"), done()],
        text_done("finished"),
    ]);
    let tools = ToolRuntime::new(temp.path()).unwrap();
    let hooks = HookRuntime::new(
        temp.path(),
        before_tool_hook(
            "gate",
            "exit 9",
            Some(crate::config::HookFailurePolicy::Block),
        ),
        true,
    )
    .unwrap();
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
    let (herdr_owner, lines) = crate::herdr::HerdrOwner::new_for_test();

    agent
        .run_print_with_tools_streaming_output_cancellable(
            &provider,
            AgentRunRequest {
                tools: Some(&tools),
                hooks: Some(&hooks),
                herdr_reporter: Some(herdr_owner.reporter()),
                ..run_request("write", temp.path())
            },
        )
        .unwrap();

    assert_eq!(
        herdr_statuses(&lines),
        vec![
            ("working".to_string(), "thinking".to_string()),
            ("working".to_string(), "running write".to_string()),
            ("idle".to_string(), "done".to_string()),
        ]
    );
}

#[test]
fn herdr_runner_setup_failure_is_blocked_before_provider_request() {
    let temp = tempfile::TempDir::new().unwrap();
    let config = crate::config::EffectiveConfig {
        provider: Some(crate::providers::OPENAI_CODEX_PROVIDER.to_string()),
        model: Some("test-model".to_string()),
        no_color: false,
        file_autocomplete_respects_gitignore: true,
        custom_providers: std::collections::BTreeMap::new(),
        thinking_level: crate::thinking::ThinkingLevel::Default,
        api_key: None,
        auth: Some(crate::config::ProviderCredential::OAuth {
            access: "test-access".to_string(),
            account_id: Some("test-account".to_string()),
        }),
        paths: crate::config::McPaths::from_root(temp.path().join("mc")),
    };
    let (herdr_owner, lines) = crate::herdr::HerdrOwner::new_for_test();

    let error = crate::agent::runner::run_provider_once_streaming(
        &config,
        &[],
        &SkillDiscovery::default(),
        crate::agent::runner::ProviderRunOptions {
            settings: Some(crate::config::Settings::default()),
            prompt: "setup failure",
            session: None,
            cwd: temp.path(),
            output_sink: None,
            selected_primary_agent: None,
            cancellation: None,
            session_title_notifier: None,
            herdr_reporter: Some(herdr_owner.reporter()),
            invocation_mode: InvocationMode::Print,
            disabled_tools: None,
            disabled_subagent_profiles: None,
            subagent_profile_discovery: None,
            mcp: None,
        },
    )
    .unwrap_err();

    assert!(!error.to_string().is_empty());
    assert_eq!(
        herdr_statuses(&lines),
        vec![
            ("working".to_string(), "thinking".to_string()),
            ("blocked".to_string(), "needs attention".to_string()),
        ]
    );
}
