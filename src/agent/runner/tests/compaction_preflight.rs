use super::*;
#[test]
fn side_provider_request_has_isolated_history_tools_skills_and_reset_guidance() {
    let temp = tempfile::TempDir::new().unwrap();
    let (base_url, server) = start_auto_compact_server(vec![Ok("done")], false);
    let (config, mut settings, primary) =
        prepare_auto_compact_fixture_with_history(&temp, &base_url, 30_000, 100);
    settings.session_titles.enabled = true;
    let manager = crate::sessions::SessionManager::new(config.paths.sessions.clone());
    let side = manager.create().unwrap();
    let primary_events = primary.read_events().unwrap().len();
    let skill_dir = config.paths.skills.join("side-check");
    std::fs::create_dir_all(&skill_dir).unwrap();
    std::fs::write(
        skill_dir.join("SKILL.md"),
        "---\nname: side-check\ndescription: Side skill marker\n---\nCheck side files.\n",
    )
    .unwrap();
    let skills = crate::skills::discover_skills(&crate::skills::SkillRoots {
        mc_skills: config.paths.skills.clone(),
        repo_skills: temp.path().join("absent-repo-skills"),
        legacy_agents_skills: temp.path().join("absent-legacy-skills"),
        additional_paths: Vec::new(),
    });
    let mut sink = AutoCompactSink::default();
    run_provider_once_streaming_with_steering(
        &config,
        &[],
        &skills,
        ProviderRunOptions {
            subagent_controls: None,
            settings: Some(settings),
            prompt: "side question #git-status",
            session: Some(&side),
            cwd: temp.path(),
            output_sink: Some(&mut sink),
            selected_primary_agent: None,
            cancellation: None,
            session_title_notifier: None,
            herdr_reporter: None,
            invocation_mode: InvocationMode::Side,
            disabled_tools: None,
            disabled_subagent_profiles: None,
            subagent_profile_discovery: None,
            mcp: None,
        },
        AgentSteering::new(),
    )
    .unwrap();
    let requests = server.join().unwrap().unwrap();
    assert_eq!(requests.len(), 1, "side must not launch title requests");
    let raw_request = String::from_utf8_lossy(&requests[0]);
    let (_, body) = raw_request.split_once("\r\n\r\n").unwrap();
    let request: serde_json::Value = serde_json::from_str(body).unwrap();
    let messages = request["messages"].as_array().unwrap();
    let system = messages[0]["content"].as_str().unwrap();
    assert!(system.contains("only available slash command is /reset"));
    assert!(!system.contains("/help"));
    assert!(!system.contains("/new"));
    assert!(system.contains("side-check"));
    assert!(
        request["tools"]
            .as_array()
            .is_some_and(|tools| !tools.is_empty())
    );
    let user = messages.last().unwrap()["content"].as_str().unwrap();
    assert!(user.contains("<context_injections>"));
    assert!(
        !messages
            .iter()
            .any(|message| message["content"] == "old answer")
    );
    assert_eq!(primary.read_events().unwrap().len(), primary_events);
    assert!(
        side.read_events()
            .unwrap()
            .iter()
            .any(|event| event.event_type == "assistant_output")
    );
}

#[test]
fn auto_compaction_forwards_title_job_before_primary_provider_error() {
    let temp = tempfile::TempDir::new().unwrap();
    let (base_url, server) = start_auto_compact_server(
        vec![Err("primary provider failed"), Err("title provider failed")],
        true,
    );
    let (config, mut settings, _) = prepare_auto_compact_fixture(&temp, &base_url, 400_000);
    let provider = config.provider_id().to_string();
    settings.session_titles = crate::config::SessionTitleSettings {
        enabled: true,
        provider: Some(provider),
        model: Some("test-model".to_string()),
    };
    crate::config::write_settings(&config.paths, &settings).unwrap();
    let session = crate::sessions::SessionManager::new(config.paths.sessions.clone())
        .create()
        .unwrap();
    let mut sink = AutoCompactSink::default();

    let error = run_auto_compact_fixture(&temp, &config, settings, &session, &mut sink, None, None)
        .unwrap_err()
        .to_string();

    assert!(error.contains("status 400"), "{error}");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    let events = loop {
        let events = session.read_events().unwrap();
        if events.iter().any(|event| {
            event.event_type == "diagnostic"
                && event.payload["category"] == "session_title_generation"
                && event.payload["reason"] == "failed"
        }) {
            break events;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "title generation did not start: {events:?}"
        );
        std::thread::sleep(std::time::Duration::from_millis(1));
    };

    assert!(events.iter().any(|event| event.event_type == "user_input"));
    assert_eq!(
        events
            .iter()
            .filter(|event| {
                event.event_type == "diagnostic"
                    && event.payload["category"] == "session_title_generation"
            })
            .count(),
        1
    );
    let requests = server.join().unwrap().unwrap();
    assert_eq!(requests.len(), 2);
    assert_eq!(
        requests
            .iter()
            .filter(|request| {
                String::from_utf8_lossy(request)
                    .contains("Infer a title from this initial user request")
            })
            .count(),
        1
    );
}

#[test]
fn herdr_runner_auto_compaction_continuation_reports_one_turn() {
    let temp = tempfile::TempDir::new().unwrap();
    let (base_url, server) = start_auto_compact_server(
        vec![Ok("first done"), Ok("summary"), Ok("continued done")],
        false,
    );
    let (config, settings, session) = prepare_auto_compact_fixture(&temp, &base_url, 30_000);
    let (herdr_owner, herdr_lines) = crate::herdr::HerdrOwner::new_for_test();
    let mut sink = AutoCompactSink::default();

    let output = run_auto_compact_fixture_with_herdr(
        &temp,
        &config,
        settings,
        &session,
        &mut sink,
        herdr_owner.reporter(),
    )
    .unwrap();

    assert!(output.text.contains("first done"));
    assert!(output.text.contains("continued done"));
    assert_eq!(server.join().unwrap().unwrap().len(), 3);
    let statuses = herdr_lines
        .lock()
        .unwrap()
        .iter()
        .map(|line| {
            let value: serde_json::Value = serde_json::from_str(line).unwrap();
            (
                value["params"]["state"].as_str().unwrap().to_string(),
                value["params"]["message"].as_str().unwrap().to_string(),
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(
        statuses,
        vec![
            ("working".to_string(), "thinking".to_string()),
            ("idle".to_string(), "done".to_string()),
        ]
    );
}

#[test]
fn auto_compaction_preflights_oversized_current_input_without_continuation() {
    let temp = tempfile::TempDir::new().unwrap();
    let (base_url, server) = start_auto_compact_server(vec![Ok("summary"), Ok("answer")], false);
    let (config, settings, session) = prepare_auto_compact_fixture(&temp, &base_url, 400_000);
    let prompt = format!("PREFLIGHT_CURRENT_INPUT_MARKER\n{}", "x".repeat(1_500_000));
    let settings = Settings {
        context: Some(crate::context::ContextBudget {
            max_tokens: 400_000,
            reserve_tokens: 0,
            ..settings.context.clone().unwrap()
        }),
        ..settings
    };
    let mut sink = AutoCompactSink::default();

    let output = run_auto_compact_fixture_with_prompt(
        &temp, &config, settings, &session, &mut sink, &prompt, None,
    )
    .unwrap();

    assert!(output.text.contains("answer"));
    let requests = server.join().unwrap().unwrap();
    assert_eq!(requests.len(), 2);
    let compaction_request = String::from_utf8_lossy(&requests[0]);
    let user_request = String::from_utf8_lossy(&requests[1]);
    assert!(compaction_request.contains("Produce the compacted continuation summary now."));
    assert!(!compaction_request.contains("PREFLIGHT_CURRENT_INPUT_MARKER"));
    assert!(user_request.contains("PREFLIGHT_CURRENT_INPUT_MARKER"));
    assert!(
        sink.events
            .iter()
            .any(|event| matches!(event, OutputEvent::CompactionTriggered { .. }))
    );
    assert!(
        sink.events
            .iter()
            .any(|event| matches!(event, OutputEvent::CompactionStarted))
    );
    assert!(
        sink.events
            .iter()
            .any(|event| matches!(event, OutputEvent::CompactionCompleted { .. }))
    );
    assert!(
        !sink
            .events
            .iter()
            .any(|event| matches!(event, OutputEvent::AutomaticUserPrompt { .. }))
    );
    let events = session.read_events().unwrap();
    assert_eq!(events[0].event_type, "compaction");
    let persisted = events
        .iter()
        .filter(|event| event.event_type == "user_input")
        .filter_map(|event| event.payload["text"].as_str())
        .filter(|text| *text == prompt)
        .count();
    assert_eq!(persisted, 1);
}

#[test]
fn auto_compaction_preflight_leaves_budget_for_post_tool_compaction() {
    let temp = tempfile::TempDir::new().unwrap();
    write_large_context_fixture(&temp);
    let (base_url, server) = start_auto_compact_server(
        vec![
            Ok("preflight summary"),
            Ok("__read_large_tool__"),
            Ok("post-tool summary"),
            Ok("continued done"),
        ],
        false,
    );
    let (config, settings, session) =
        prepare_auto_compact_fixture_with_history(&temp, &base_url, 390_000, 200_000);
    let prompt = format!("PREFLIGHT_TOOL_GROWTH_MARKER\n{}", "x".repeat(1_500_000));
    let settings = Settings {
        context: Some(crate::context::ContextBudget {
            max_tokens: 400_000,
            reserve_tokens: 0,
            ..settings.context.clone().unwrap()
        }),
        ..settings
    };
    let mut sink = AutoCompactSink::default();

    let output = run_auto_compact_fixture_with_prompt(
        &temp, &config, settings, &session, &mut sink, &prompt, None,
    )
    .unwrap();

    let requests = server.join().unwrap().unwrap();
    assert_eq!(requests.len(), 4);
    assert_eq!(
        sink.events
            .iter()
            .filter(|event| matches!(event, OutputEvent::CompactionStarted))
            .count(),
        2
    );
    assert!(output.text.contains("continued done"));
    assert_eq!(output.tool_results.len(), 1);
    // Both summary requests plus the final response report 29 tokens each.
    assert_eq!(output.total_tokens, Some(87));
    assert_eq!(
        sink.events
            .iter()
            .filter(|event| matches!(
                event,
                OutputEvent::UsageSnapshot {
                    final_usage: true,
                    ..
                }
            ))
            .count(),
        3
    );
    assert!(String::from_utf8_lossy(&requests[2]).contains("IN_TURN_CONTEXT_OVERFLOW_MARKER"));
    assert_no_failed_turn_status(&session);
}

#[test]
fn auto_compaction_preflight_cancellation_preserves_identity_and_session() {
    let temp = tempfile::TempDir::new().unwrap();
    let (base_url, server) = start_auto_compact_server(Vec::new(), false);
    let (config, settings, session) = prepare_auto_compact_fixture(&temp, &base_url, 30_000);
    let prompt = format!("PREFLIGHT_CANCEL_MARKER\n{}", "x".repeat(1_500_000));
    let settings = Settings {
        context: Some(crate::context::ContextBudget {
            max_tokens: 400_000,
            reserve_tokens: 0,
            ..settings.context.clone().unwrap()
        }),
        ..settings
    };
    let cancelled = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let mut sink = AutoCompactSink {
        cancel_on_started: Some(Arc::clone(&cancelled)),
        ..AutoCompactSink::default()
    };

    let error = run_auto_compact_fixture_with_prompt(
        &temp,
        &config,
        settings,
        &session,
        &mut sink,
        &prompt,
        Some(cancelled),
    )
    .unwrap_err();

    assert!(is_run_canceled(&error), "{error}");
    assert!(server.join().unwrap().unwrap().is_empty());
    assert!(
        !session
            .read_events()
            .unwrap()
            .iter()
            .any(|event| event.event_type == "compaction")
    );
    assert!(sink.events.iter().any(|event| matches!(
        event,
        OutputEvent::Diagnostic { level, message }
            if level == "warning" && message.contains("preflight compaction canceled")
    )));
}

#[test]
fn auto_compaction_skips_preflight_when_prompt_without_history_exceeds_budget() {
    let temp = tempfile::TempDir::new().unwrap();
    let (base_url, server) = start_auto_compact_server(Vec::new(), false);
    let (config, settings, session) = prepare_auto_compact_fixture(&temp, &base_url, 30_000);
    let prompt = format!("STATIC_OVERFLOW_MARKER\n{}", "x".repeat(200_000));
    let settings = Settings {
        context: Some(crate::context::ContextBudget {
            max_tokens: 40_000,
            reserve_tokens: 0,
            ..settings.context.clone().unwrap()
        }),
        ..settings
    };
    let mut sink = AutoCompactSink::default();

    let error = run_auto_compact_fixture_with_prompt(
        &temp, &config, settings, &session, &mut sink, &prompt, None,
    )
    .unwrap_err()
    .to_string();

    assert!(
        error.contains("full session history request is estimated"),
        "{error}"
    );
    assert!(server.join().unwrap().unwrap().is_empty());
    assert!(
        !sink
            .events
            .iter()
            .any(|event| matches!(event, OutputEvent::CompactionTriggered { .. }))
    );
    assert!(
        !session
            .read_events()
            .unwrap()
            .iter()
            .any(|event| event.event_type == "compaction")
    );
}

#[test]
fn provider_prompt_rejection_compacts_and_resumes_initial_or_tool_request() {
    for after_tool in [false, true] {
        let temp = tempfile::TempDir::new().unwrap();
        write_large_context_fixture(&temp);
        let mut responses = Vec::new();
        if after_tool {
            responses.push(Ok("__read_large_tool__"));
        }
        responses.extend([Ok("summary"), Ok("continued done")]);
        let (base_url, server) = start_auto_compact_server(responses, false);
        let (config, settings, session) =
            prepare_auto_compact_fixture_with_history(&temp, &base_url, 400_000, 100);
        let mut sink = AutoCompactSink::default();
        let (output, request_count) = run_prompt_rejection_fixture(
            &temp,
            &config,
            settings,
            &session,
            &mut sink,
            vec![usize::from(after_tool)],
        );
        let output = output.unwrap();
        assert!(output.text.contains("continued done"));
        assert_eq!(output.tool_results.len(), usize::from(after_tool));
        assert_eq!(request_count, 2 + usize::from(after_tool));
        let http_requests = server.join().unwrap().unwrap();
        let summary_request = String::from_utf8_lossy(&http_requests[usize::from(after_tool)]);
        assert_eq!(summary_request.matches("finish current task").count(), 1);
        assert!(summary_request.contains("old answer"));
        if after_tool {
            assert!(summary_request.contains("IN_TURN_CONTEXT_OVERFLOW_MARKER"));
            assert!(output.text.contains("first done"));
        }
        assert!(sink.events.iter().any(|event| matches!(
            event, OutputEvent::CompactionTriggered { threshold, .. }
                if threshold == "provider rejected prompt as too long"
        )));
        assert!(sink.events.iter().any(|event| matches!(
            event, OutputEvent::AutomaticUserPrompt { text } if text == "continue"
        )));
        assert_no_failed_turn_status(&session);
        let events = session.read_events().unwrap();
        assert_eq!(
            events
                .iter()
                .filter(|event| event.event_type == "compaction")
                .count(),
            1
        );
        assert!(events.iter().any(|event| event.event_type == "user_input"
            && event.payload["origin"] == "automatic_compaction"));
    }
}

#[test]
fn provider_prompt_rejection_stops_after_failed_compaction_or_second_rejection() {
    for summary_fails in [false, true] {
        let temp = tempfile::TempDir::new().unwrap();
        let response = if summary_fails {
            Err("summary failed")
        } else {
            Ok("summary")
        };
        let (base_url, server) = start_auto_compact_server(vec![response], false);
        let (config, mut settings, session) =
            prepare_auto_compact_fixture_with_history(&temp, &base_url, 400_000, 100);
        // Unlimited ordinary compaction must not cause repeated rejected retries.
        settings.compaction.auto.max_compactions_per_run = Some(0);
        let mut sink = AutoCompactSink::default();
        let (output, request_count) =
            run_prompt_rejection_fixture(&temp, &config, settings, &session, &mut sink, vec![0, 1]);
        let error = output.unwrap_err().to_string();
        assert_eq!(request_count, if summary_fails { 1 } else { 2 });
        assert_eq!(server.join().unwrap().unwrap().len(), 1);
        assert_eq!(
            sink.events
                .iter()
                .filter(|event| matches!(event, OutputEvent::CompactionStarted))
                .count(),
            1
        );
        let events = session.read_events().unwrap();
        if summary_fails {
            assert!(
                error.contains("old primary remains authoritative"),
                "{error}"
            );
            assert!(!events.iter().any(|event| event.event_type == "compaction"));
            assert!(
                events
                    .iter()
                    .any(|event| event.payload["text"] == "finish current task")
            );
            assert!(
                !sink
                    .events
                    .iter()
                    .any(|event| matches!(event, OutputEvent::AutomaticUserPrompt { .. }))
            );
        } else {
            assert!(error.contains("prompt as too long"), "{error}");
            assert_eq!(
                events
                    .iter()
                    .filter(|event| event.event_type == "compaction")
                    .count(),
                1
            );
        }
    }
}

#[test]
fn auto_compaction_triggers_at_soft_threshold_inside_tool_continuation_with_both_triggers() {
    let temp = tempfile::TempDir::new().unwrap();
    write_large_context_fixture(&temp);
    let (base_url, server) = start_auto_compact_server(
        vec![
            Ok("__read_large_tool__"),
            Ok("summary"),
            Ok("continued done"),
            Ok("recursive compaction must not run"),
        ],
        true,
    );
    let (config, settings, session) =
        prepare_auto_compact_fixture_with_history(&temp, &base_url, 70_000, 100);
    let mut settings = Settings {
        context: Some(crate::context::ContextBudget {
            max_tokens: 300_000,
            reserve_tokens: 0,
            ..settings.context.clone().unwrap()
        }),
        ..settings
    };
    settings.compaction.auto.threshold_percent = Some(25);
    let mut sink = AutoCompactSink::default();

    let output =
        run_auto_compact_fixture(&temp, &config, settings, &session, &mut sink, None, None)
            .unwrap();

    let requests = server.join().unwrap().unwrap();
    assert_eq!(requests.len(), 3);
    assert!(output.text.contains("first done"));
    assert!(output.text.contains("continued done"));
    assert_eq!(output.tool_results.len(), 1);
    let compaction_request = String::from_utf8_lossy(&requests[1]);
    assert!(compaction_request.contains("IN_TURN_CONTEXT_OVERFLOW_MARKER"));
    assert!(sink.events.iter().any(|event| matches!(
        event,
        OutputEvent::CompactionTriggered {
            current_tokens,
            threshold,
            ..
        } if *current_tokens >= 70_000
            && *current_tokens < 300_000
            && threshold == "25% or 70000 tokens"
    )));
    assert!(sink.events.iter().any(|event| matches!(
        event,
        OutputEvent::AutomaticUserPrompt { text } if text == "continue"
    )));
    assert_no_failed_turn_status(&session);
}

#[test]
fn auto_compaction_recovers_from_hard_in_turn_context_overflow_without_false_failure() {
    let temp = tempfile::TempDir::new().unwrap();
    write_large_context_fixture(&temp);
    let (base_url, server) = start_auto_compact_server(
        vec![
            Ok("__read_large_tool__"),
            Ok("summary"),
            Ok("continued done"),
        ],
        false,
    );
    let (config, settings, session) =
        prepare_auto_compact_fixture_with_history(&temp, &base_url, 300_000, 100);
    let settings = Settings {
        context: Some(crate::context::ContextBudget {
            max_tokens: 80_000,
            reserve_tokens: 0,
            ..settings.context.clone().unwrap()
        }),
        ..settings
    };
    let mut sink = AutoCompactSink::default();

    let output =
        run_auto_compact_fixture(&temp, &config, settings, &session, &mut sink, None, None)
            .unwrap();

    assert!(output.text.contains("continued done"));
    assert_eq!(server.join().unwrap().unwrap().len(), 3);
    assert!(sink.events.iter().any(|event| matches!(
        event,
        OutputEvent::CompactionTriggered { current_tokens, threshold, .. }
            if *current_tokens > 80_000
                && threshold == "continuation hard budget (80000 tokens)"
    )));
    assert_no_failed_turn_status(&session);
}

#[test]
fn auto_compaction_can_repeat_after_new_tool_growth() {
    let temp = tempfile::TempDir::new().unwrap();
    write_large_context_fixture(&temp);
    let (base_url, server) = start_auto_compact_server(
        vec![
            Ok("__read_large_tool__"),
            Ok("first summary"),
            Ok("__read_large_tool__"),
            Ok("second summary"),
            Ok("final done"),
        ],
        false,
    );
    let (config, settings, session) =
        prepare_auto_compact_fixture_with_history(&temp, &base_url, 70_000, 100);
    let settings = Settings {
        context: Some(crate::context::ContextBudget {
            max_tokens: 300_000,
            reserve_tokens: 0,
            ..settings.context.clone().unwrap()
        }),
        ..settings
    };
    let mut sink = AutoCompactSink::default();

    let output =
        run_auto_compact_fixture(&temp, &config, settings, &session, &mut sink, None, None)
            .unwrap();

    let requests = server.join().unwrap().unwrap();
    assert_eq!(requests.len(), 5);
    assert_eq!(
        sink.events
            .iter()
            .filter(|event| matches!(event, OutputEvent::CompactionStarted))
            .count(),
        2
    );
    assert_eq!(
        sink.events
            .iter()
            .filter(|event| matches!(event, OutputEvent::CompactionCompleted { .. }))
            .count(),
        2
    );
    assert_eq!(output.tool_results.len(), 2);
    assert!(output.text.contains("final done"));
    assert_no_failed_turn_status(&session);
}

#[test]
fn auto_compaction_zero_allows_more_than_five_compactions_after_new_tool_growth() {
    let temp = tempfile::TempDir::new().unwrap();
    write_large_context_fixture(&temp);
    let (base_url, server) = start_auto_compact_server(
        vec![
            Ok("__read_large_tool__"),
            Ok("first summary"),
            Ok("__read_large_tool__"),
            Ok("second summary"),
            Ok("__read_large_tool__"),
            Ok("third summary"),
            Ok("__read_large_tool__"),
            Ok("fourth summary"),
            Ok("__read_large_tool__"),
            Ok("fifth summary"),
            Ok("__read_large_tool__"),
            Ok("sixth summary"),
            Ok("final done"),
        ],
        false,
    );
    let (config, settings, session) =
        prepare_auto_compact_fixture_with_history(&temp, &base_url, 70_000, 100);
    let mut settings = Settings {
        context: Some(crate::context::ContextBudget {
            max_tokens: 300_000,
            reserve_tokens: 0,
            ..settings.context.clone().unwrap()
        }),
        ..settings
    };
    settings.compaction.auto.max_compactions_per_run = Some(0);
    let mut sink = AutoCompactSink::default();

    let output =
        run_auto_compact_fixture(&temp, &config, settings, &session, &mut sink, None, None)
            .unwrap();

    let requests = server.join().unwrap().unwrap();
    assert_eq!(requests.len(), 13);
    assert!(String::from_utf8_lossy(&requests[11]).contains("IN_TURN_CONTEXT_OVERFLOW_MARKER"));
    assert_eq!(
        sink.events
            .iter()
            .filter(|event| matches!(event, OutputEvent::CompactionStarted))
            .count(),
        6
    );
    assert_eq!(
        sink.events
            .iter()
            .filter(|event| matches!(event, OutputEvent::CompactionCompleted { .. }))
            .count(),
        6
    );
    assert_eq!(output.tool_results.len(), 6);
    assert!(output.text.contains("final done"));
    assert_no_failed_turn_status(&session);
}

#[test]
fn auto_compaction_respects_configured_limit_after_new_tool_growth() {
    let temp = tempfile::TempDir::new().unwrap();
    write_large_context_fixture(&temp);
    let (base_url, server) = start_auto_compact_server(
        vec![
            Ok("__read_large_tool__"),
            Ok("first summary"),
            Ok("__read_large_tool__"),
            Ok("final done"),
        ],
        false,
    );
    let (config, settings, session) =
        prepare_auto_compact_fixture_with_history(&temp, &base_url, 70_000, 100);
    let mut settings = Settings {
        context: Some(crate::context::ContextBudget {
            max_tokens: 300_000,
            reserve_tokens: 0,
            ..settings.context.clone().unwrap()
        }),
        ..settings
    };
    settings.compaction.auto.max_compactions_per_run = Some(1);
    let mut sink = AutoCompactSink::default();

    let output =
        run_auto_compact_fixture(&temp, &config, settings, &session, &mut sink, None, None)
            .unwrap();

    assert_eq!(server.join().unwrap().unwrap().len(), 4);
    assert_eq!(
        sink.events
            .iter()
            .filter(|event| matches!(event, OutputEvent::CompactionStarted))
            .count(),
        1
    );
    assert_eq!(output.tool_results.len(), 2);
    assert!(output.text.contains("final done"));
    assert_no_failed_turn_status(&session);
}

#[test]
fn auto_compaction_preflight_consumes_configured_limit() {
    let temp = tempfile::TempDir::new().unwrap();
    write_large_context_fixture(&temp);
    let (base_url, server) = start_auto_compact_server(
        vec![
            Ok("preflight summary"),
            Ok("__read_large_tool__"),
            Ok("post-tool compaction must not run"),
        ],
        true,
    );
    let (config, settings, session) =
        prepare_auto_compact_fixture_with_history(&temp, &base_url, 390_000, 200_000);
    let prompt = format!("PREFLIGHT_LIMIT_MARKER\n{}", "x".repeat(1_500_000));
    let mut settings = Settings {
        context: Some(crate::context::ContextBudget {
            max_tokens: 400_000,
            reserve_tokens: 0,
            ..settings.context.clone().unwrap()
        }),
        ..settings
    };
    settings.compaction.auto.max_compactions_per_run = Some(1);
    let mut sink = AutoCompactSink::default();

    let error = run_auto_compact_fixture_with_prompt(
        &temp, &config, settings, &session, &mut sink, &prompt, None,
    )
    .unwrap_err()
    .to_string();

    assert!(
        error.contains("full session history request is estimated"),
        "{error}"
    );
    assert_eq!(server.join().unwrap().unwrap().len(), 2);
    assert_eq!(
        sink.events
            .iter()
            .filter(|event| matches!(event, OutputEvent::CompactionStarted))
            .count(),
        1
    );
}

#[cfg(unix)]
#[test]
fn in_turn_context_overflow_does_not_compact_degraded_persistence() {
    use std::os::unix::fs::PermissionsExt;

    let temp = tempfile::TempDir::new().unwrap();
    write_large_context_fixture(&temp);
    let (base_url, server) = start_auto_compact_server(
        vec![Ok("__read_large_tool__"), Ok("compaction must not run")],
        true,
    );
    let (config, settings, session) =
        prepare_auto_compact_fixture_with_history(&temp, &base_url, 70_000, 100);
    let settings = Settings {
        context: Some(crate::context::ContextBudget {
            max_tokens: 80_000,
            reserve_tokens: 0,
            ..settings.context.clone().unwrap()
        }),
        ..settings
    };
    let mut sink = AutoCompactSink {
        make_session_read_only_on_tool_result: Some(session.path().to_path_buf()),
        ..AutoCompactSink::default()
    };

    let error = run_auto_compact_fixture(&temp, &config, settings, &session, &mut sink, None, None)
        .unwrap_err()
        .to_string();
    std::fs::set_permissions(session.path(), std::fs::Permissions::from_mode(0o600)).unwrap();

    assert!(error.contains("full session history request is estimated"));
    assert_eq!(server.join().unwrap().unwrap().len(), 1);
    assert!(
        !sink
            .events
            .iter()
            .any(|event| matches!(event, OutputEvent::CompactionTriggered { .. }))
    );
}
