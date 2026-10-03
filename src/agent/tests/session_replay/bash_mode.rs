use super::*;

#[test]
fn agent_session_normalizes_empty_provider_and_model() {
    let agent = AgentSession::new("  ", &[], &SkillDiscovery::default()).with_provider_id("  ");

    assert_eq!(agent.model, "model");
    assert_eq!(agent.provider_id, "provider");
}

#[test]
fn bash_mode_runner_emits_transient_tool_events_without_auth_or_session_persistence() {
    let temp = tempfile::TempDir::new().unwrap();
    let paths = crate::config::McPaths::from_root(temp.path().join("mc"));
    let config = crate::config::EffectiveConfig {
        provider: Some(crate::providers::OPENAI_CODEX_PROVIDER.to_string()),
        model: Some("test-model".to_string()),
        no_color: false,
        file_autocomplete_respects_gitignore: true,
        custom_providers: std::collections::BTreeMap::new(),
        thinking_level: crate::thinking::ThinkingLevel::Default,
        auth: None,
        paths,
    };
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    let skills = SkillDiscovery::default();
    let mut sink = CapturingOutputSink::default();
    let (herdr_owner, herdr_lines) = crate::herdr::HerdrOwner::new_for_test();

    let output = runner::run_bash_mode_once(
        &config,
        &skills,
        runner::ProviderRunOptions {
            subagent_controls: None,
            settings: Some(crate::config::Settings::default()),
            prompt: "!printf hi",
            session: Some(&session),
            cwd: temp.path(),
            output_sink: Some(&mut sink),
            selected_primary_agent: None,
            cancellation: None,
            session_title_notifier: None,
            herdr_reporter: Some(herdr_owner.reporter()),

            invocation_mode: crate::output::InvocationMode::MissionControl,
            disabled_tools: None,
            disabled_subagent_profiles: None,
            subagent_profile_discovery: None,
            mcp: None,
        },
    )
    .unwrap();

    assert_eq!(output.tool_results.len(), 1);
    assert!(
        output.tool_results[0].success,
        "{}",
        output.tool_results[0].content
    );
    assert_eq!(output.tool_results[0].metadata["stdout"], "hi");
    assert!(matches!(sink.outputs[0], OutputEvent::SessionHeader { .. }));
    assert!(
        matches!(sink.outputs[1], OutputEvent::BashCommand { ref command } if command == "printf hi")
    );
    assert!(
        !sink
            .outputs
            .iter()
            .any(|event| matches!(event, OutputEvent::UserPrompt { .. }))
    );
    assert!(sink.outputs.iter().any(
        |event| matches!(event, OutputEvent::ToolStarted { call, .. } if call.name == "bash")
    ));
    assert!(sink.outputs.iter().any(|event| matches!(event, OutputEvent::ToolResult { call, result, .. } if call.name == "bash" && result.metadata["stdout"] == "hi")));
    let events = session.read_events().unwrap();
    assert!(events.is_empty(), "events: {events:?}");
    assert_eq!(
        herdr_statuses(&herdr_lines),
        vec![
            ("working".to_string(), "running bash".to_string()),
            ("idle".to_string(), "done".to_string()),
        ]
    );
}

#[test]
fn bash_mode_runner_failure_stays_transient_to_session() {
    let temp = tempfile::TempDir::new().unwrap();
    let paths = crate::config::McPaths::from_root(temp.path().join("mc"));
    crate::config::write_settings(&paths, &crate::config::Settings::default()).unwrap();
    let config = crate::config::EffectiveConfig {
        provider: Some(crate::providers::OPENAI_CODEX_PROVIDER.to_string()),
        model: Some("test-model".to_string()),
        no_color: false,
        file_autocomplete_respects_gitignore: true,
        custom_providers: std::collections::BTreeMap::new(),
        thinking_level: crate::thinking::ThinkingLevel::Default,
        auth: None,
        paths,
    };
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    let skills = SkillDiscovery::default();
    let mut sink = CapturingOutputSink::default();
    let (herdr_owner, herdr_lines) = crate::herdr::HerdrOwner::new_for_test();

    let output = runner::run_bash_mode_once(
        &config,
        &skills,
        runner::ProviderRunOptions {
            subagent_controls: None,
            settings: Some(crate::config::Settings::default()),
            prompt: "!printf err >&2; exit 7",
            session: Some(&session),
            cwd: temp.path(),
            output_sink: Some(&mut sink),
            selected_primary_agent: None,
            cancellation: None,
            session_title_notifier: None,
            herdr_reporter: Some(herdr_owner.reporter()),

            invocation_mode: crate::output::InvocationMode::MissionControl,
            disabled_tools: None,
            disabled_subagent_profiles: None,
            subagent_profile_discovery: None,
            mcp: None,
        },
    )
    .unwrap();

    assert_eq!(output.tool_results.len(), 1);
    assert!(!output.tool_results[0].success);
    assert_eq!(output.tool_results[0].metadata["exit_code"], 7);
    assert!(sink.outputs.iter().any(|event| matches!(event, OutputEvent::ToolResult { call, result, .. } if call.name == "bash" && result.metadata["exit_code"] == 7)));
    let events = session.read_events().unwrap();
    assert!(events.is_empty(), "events: {events:?}");
    assert_eq!(
        herdr_statuses(&herdr_lines),
        vec![
            ("working".to_string(), "running bash".to_string()),
            ("blocked".to_string(), "needs attention".to_string()),
        ]
    );
    let herdr_payload = herdr_lines.lock().unwrap().join("\n");
    for forbidden in [
        "printf err",
        "exit 7",
        "test-model",
        "openai-codex",
        "session",
    ] {
        assert!(
            !herdr_payload.contains(forbidden),
            "HERDR leaked {forbidden}"
        );
    }
}

#[test]
fn bash_mode_hook_diagnostic_stays_transient_to_session() {
    let temp = tempfile::TempDir::new().unwrap();
    let paths = crate::config::McPaths::from_root(temp.path().join("mc"));
    let settings = crate::config::Settings {
        hooks: crate::config::HookSettings {
            enabled: true,
            before_tool: vec![crate::config::HookDefinition {
                label: Some("warn-hook".to_string()),
                command: "printf hookfail >&2; exit 2".to_string(),
                failure_policy: Some(crate::config::HookFailurePolicy::Block),
                ..Default::default()
            }],
            ..Default::default()
        },
        ..Default::default()
    };
    let config = crate::config::EffectiveConfig {
        provider: Some(crate::providers::OPENAI_CODEX_PROVIDER.to_string()),
        model: Some("test-model".to_string()),
        no_color: false,
        file_autocomplete_respects_gitignore: true,
        custom_providers: std::collections::BTreeMap::new(),
        thinking_level: crate::thinking::ThinkingLevel::Default,
        auth: None,
        paths,
    };
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    let skills = SkillDiscovery::default();
    let mut sink = CapturingOutputSink::default();
    let (herdr_owner, herdr_lines) = crate::herdr::HerdrOwner::new_for_test();

    runner::run_bash_mode_once(
        &config,
        &skills,
        runner::ProviderRunOptions {
            subagent_controls: None,
            settings: Some(settings),
            prompt: "!printf hi",
            session: Some(&session),
            cwd: temp.path(),
            output_sink: Some(&mut sink),
            selected_primary_agent: None,
            cancellation: None,
            session_title_notifier: None,
            herdr_reporter: Some(herdr_owner.reporter()),

            invocation_mode: crate::output::InvocationMode::MissionControl,
            disabled_tools: None,
            disabled_subagent_profiles: None,
            subagent_profile_discovery: None,
            mcp: None,
        },
    )
    .unwrap();

    assert!(sink.outputs.iter().any(
        |event| matches!(event, OutputEvent::HookDiagnostic { diagnostic } if diagnostic.label == "warn-hook")
    ));
    let events = session.read_events().unwrap();
    assert!(events.is_empty(), "events: {events:?}");
    assert_eq!(
        herdr_statuses(&herdr_lines),
        vec![
            ("working".to_string(), "running bash".to_string()),
            ("blocked".to_string(), "needs attention".to_string()),
        ]
    );
}

#[test]
fn bash_mode_initial_cancellation_reports_cancelled_without_running() {
    let temp = tempfile::TempDir::new().unwrap();
    let config = crate::config::EffectiveConfig {
        provider: Some(crate::providers::OPENAI_CODEX_PROVIDER.to_string()),
        model: Some("test-model".to_string()),
        no_color: false,
        file_autocomplete_respects_gitignore: true,
        custom_providers: std::collections::BTreeMap::new(),
        thinking_level: crate::thinking::ThinkingLevel::Default,
        auth: None,
        paths: crate::config::McPaths::from_root(temp.path().join("mc")),
    };
    let cancel = Arc::new(AtomicBool::new(true));
    let (herdr_owner, herdr_lines) = crate::herdr::HerdrOwner::new_for_test();

    let error = runner::run_bash_mode_once(
        &config,
        &SkillDiscovery::default(),
        runner::ProviderRunOptions {
            subagent_controls: None,
            settings: Some(crate::config::Settings::default()),
            prompt: "!printf hi",
            session: None,
            cwd: temp.path(),
            output_sink: None,
            selected_primary_agent: None,
            cancellation: Some(cancel),
            session_title_notifier: None,
            herdr_reporter: Some(herdr_owner.reporter()),
            invocation_mode: crate::output::InvocationMode::MissionControl,
            disabled_tools: None,
            disabled_subagent_profiles: None,
            subagent_profile_discovery: None,
            mcp: None,
        },
    )
    .unwrap_err();

    assert!(is_run_canceled(&error));
    assert_eq!(
        herdr_statuses(&herdr_lines),
        vec![("idle".to_string(), "cancelled".to_string())]
    );
}

#[test]
fn bash_mode_cancellation_during_tool_is_cancelled() {
    for point in [BashCancelPoint::ToolStarted, BashCancelPoint::ToolResult] {
        let temp = tempfile::TempDir::new().unwrap();
        let config = crate::config::EffectiveConfig {
            provider: Some(crate::providers::OPENAI_CODEX_PROVIDER.to_string()),
            model: Some("test-model".to_string()),
            no_color: false,
            file_autocomplete_respects_gitignore: true,
            custom_providers: std::collections::BTreeMap::new(),
            thinking_level: crate::thinking::ThinkingLevel::Default,
            auth: None,
            paths: crate::config::McPaths::from_root(temp.path().join("mc")),
        };
        let cancel = Arc::new(AtomicBool::new(false));
        let mut sink = BashCancelSink {
            cancel: Arc::clone(&cancel),
            point,
        };
        let (herdr_owner, herdr_lines) = crate::herdr::HerdrOwner::new_for_test();

        let error = runner::run_bash_mode_once(
            &config,
            &SkillDiscovery::default(),
            runner::ProviderRunOptions {
                subagent_controls: None,
                settings: Some(crate::config::Settings::default()),
                prompt: "!printf hi",
                session: None,
                cwd: temp.path(),
                output_sink: Some(&mut sink),
                selected_primary_agent: None,
                cancellation: Some(cancel),
                session_title_notifier: None,
                herdr_reporter: Some(herdr_owner.reporter()),
                invocation_mode: crate::output::InvocationMode::MissionControl,
                disabled_tools: None,
                disabled_subagent_profiles: None,
                subagent_profile_discovery: None,
                mcp: None,
            },
        )
        .unwrap_err();

        assert!(is_run_canceled(&error));
        assert_eq!(
            herdr_statuses(&herdr_lines),
            vec![
                ("working".to_string(), "running bash".to_string()),
                ("idle".to_string(), "cancelled".to_string()),
            ]
        );
    }
}

#[test]
fn bash_mode_parse_failure_reports_blocked_without_running() {
    let temp = tempfile::TempDir::new().unwrap();
    let config = crate::config::EffectiveConfig {
        provider: Some(crate::providers::OPENAI_CODEX_PROVIDER.to_string()),
        model: Some("test-model".to_string()),
        no_color: false,
        file_autocomplete_respects_gitignore: true,
        custom_providers: std::collections::BTreeMap::new(),
        thinking_level: crate::thinking::ThinkingLevel::Default,
        auth: None,
        paths: crate::config::McPaths::from_root(temp.path().join("mc")),
    };
    let (herdr_owner, herdr_lines) = crate::herdr::HerdrOwner::new_for_test();

    let error = runner::run_bash_mode_once(
        &config,
        &SkillDiscovery::default(),
        runner::ProviderRunOptions {
            subagent_controls: None,
            settings: Some(crate::config::Settings::default()),
            prompt: "not bash",
            session: None,
            cwd: temp.path(),
            output_sink: None,
            selected_primary_agent: None,
            cancellation: None,
            session_title_notifier: None,
            herdr_reporter: Some(herdr_owner.reporter()),
            invocation_mode: crate::output::InvocationMode::MissionControl,
            disabled_tools: None,
            disabled_subagent_profiles: None,
            subagent_profile_discovery: None,
            mcp: None,
        },
    )
    .unwrap_err();

    assert!(error.to_string().contains("bash-mode prompt"));
    assert_eq!(
        herdr_statuses(&herdr_lines),
        vec![("blocked".to_string(), "needs attention".to_string())]
    );
}

#[test]
fn bash_mode_output_setup_failure_reports_blocked_without_running() {
    let temp = tempfile::TempDir::new().unwrap();
    let config = crate::config::EffectiveConfig {
        provider: Some(crate::providers::OPENAI_CODEX_PROVIDER.to_string()),
        model: Some("test-model".to_string()),
        no_color: false,
        file_autocomplete_respects_gitignore: true,
        custom_providers: std::collections::BTreeMap::new(),
        thinking_level: crate::thinking::ThinkingLevel::Default,
        auth: None,
        paths: crate::config::McPaths::from_root(temp.path().join("mc")),
    };
    let mut sink = FailingOutputSink::new(SinkFailurePoint::ActivityStarted);
    let (herdr_owner, herdr_lines) = crate::herdr::HerdrOwner::new_for_test();

    let error = runner::run_bash_mode_once(
        &config,
        &SkillDiscovery::default(),
        runner::ProviderRunOptions {
            subagent_controls: None,
            settings: Some(crate::config::Settings::default()),
            prompt: "!printf hi",
            session: None,
            cwd: temp.path(),
            output_sink: Some(&mut sink),
            selected_primary_agent: None,
            cancellation: None,
            session_title_notifier: None,
            herdr_reporter: Some(herdr_owner.reporter()),
            invocation_mode: crate::output::InvocationMode::MissionControl,
            disabled_tools: None,
            disabled_subagent_profiles: None,
            subagent_profile_discovery: None,
            mcp: None,
        },
    )
    .unwrap_err();

    assert_eq!(error.to_string(), "sink activity broke");
    assert_eq!(
        herdr_statuses(&herdr_lines),
        vec![("blocked".to_string(), "needs attention".to_string())]
    );
}

#[test]
fn bash_mode_subagent_invocation_is_silent_to_herdr() {
    let temp = tempfile::TempDir::new().unwrap();
    let config = crate::config::EffectiveConfig {
        provider: Some(crate::providers::OPENAI_CODEX_PROVIDER.to_string()),
        model: Some("test-model".to_string()),
        no_color: false,
        file_autocomplete_respects_gitignore: true,
        custom_providers: std::collections::BTreeMap::new(),
        thinking_level: crate::thinking::ThinkingLevel::Default,
        auth: None,
        paths: crate::config::McPaths::from_root(temp.path().join("mc")),
    };
    let (herdr_owner, herdr_lines) = crate::herdr::HerdrOwner::new_for_test();

    let output = runner::run_bash_mode_once(
        &config,
        &SkillDiscovery::default(),
        runner::ProviderRunOptions {
            subagent_controls: None,
            settings: Some(crate::config::Settings::default()),
            prompt: "!printf hi",
            session: None,
            cwd: temp.path(),
            output_sink: None,
            selected_primary_agent: None,
            cancellation: None,
            session_title_notifier: None,
            herdr_reporter: Some(herdr_owner.reporter()),
            invocation_mode: crate::output::InvocationMode::Subagent,
            disabled_tools: None,
            disabled_subagent_profiles: None,
            subagent_profile_discovery: None,
            mcp: None,
        },
    )
    .unwrap();

    assert_eq!(output.tool_results.len(), 1);
    assert!(output.tool_results[0].success);
    assert!(herdr_lines.lock().unwrap().is_empty());
}
