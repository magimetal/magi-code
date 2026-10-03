use super::*;

#[test]
fn agent_requested_compaction_resumes_even_after_recovery_with_auto_disabled() {
    for auto_enabled in [false, true] {
        for after_recovery in [false, true] {
            let temp = tempfile::TempDir::new().unwrap();
            let mut responses = Vec::new();
            if after_recovery {
                responses.push(Ok("__reasoning_only__"));
            }
            responses.extend([
                Ok("__request_compaction__"),
                Ok("summary"),
                Ok("continued done"),
            ]);
            let (base_url, server) = start_auto_compact_server(responses, true);
            let (config, mut settings, session) =
                prepare_auto_compact_fixture_with_history(&temp, &base_url, 400_000, 100);
            settings.compaction.auto.enabled = auto_enabled;
            let mut sink = AutoCompactSink::default();

            let output = run_auto_compact_fixture_in_mode(
                &temp,
                &config,
                settings,
                &session,
                &mut sink,
                None,
                None,
                InvocationMode::MissionControl,
            )
            .unwrap();

            assert!(
                output.text.contains("continued done"),
                "auto_enabled={auto_enabled}, after_recovery={after_recovery}"
            );
            let requests = server.join().unwrap().unwrap();
            assert_eq!(requests.len(), 3 + usize::from(after_recovery));
            let summary_request =
                String::from_utf8_lossy(&requests[1 + usize::from(after_recovery)]);
            assert!(summary_request.contains("Keep the next step: finish current task."));
            assert!(sink.events.iter().any(|event| matches!(
                event, OutputEvent::CompactionTriggered { threshold, .. }
                    if threshold == "agent-requested compaction"
            )));
            assert!(sink.events.iter().any(|event| matches!(
                event, OutputEvent::AutomaticUserPrompt { text } if text == "continue"
            )));
            let events = session.read_events().unwrap();
            assert!(events.iter().any(|event| event.event_type == "user_input"
                && event.payload["origin"] == "automatic_compaction"
                && event.payload["text"] == "continue"));
            assert_no_failed_turn_status(&session);
        }
    }
}

#[test]
fn auto_compaction_rotates_then_persists_and_sends_labeled_continue() {
    let temp = tempfile::TempDir::new().unwrap();
    let (base_url, server) = start_auto_compact_server(
        vec![
            Ok("first done"),
            Ok("summary"),
            Ok("continued done"),
            Ok("recursive compaction must not run"),
        ],
        true,
    );
    let (config, mut settings, session) = prepare_auto_compact_fixture(&temp, &base_url, 30_000);
    settings.compaction.auto.threshold_percent = Some(90);
    let mut sink = AutoCompactSink::default();

    let output =
        run_auto_compact_fixture(&temp, &config, settings, &session, &mut sink, None, None)
            .unwrap();

    let requests = server.join().unwrap().unwrap();
    assert_eq!(requests.len(), 3);
    assert!(output.text.contains("first done"));
    assert!(output.text.contains("continued done"));
    assert!(sink.events.iter().any(|event| matches!(
        event,
        OutputEvent::CompactionTriggered {
            current_tokens,
            threshold,
            ..
        } if *current_tokens >= 30_000 && threshold == "90% or 30000 tokens"
    )));
    assert!(sink.events.iter().any(|event| matches!(
        event,
        OutputEvent::AutomaticUserPrompt { text } if text == "continue"
    )));
    let events = session.read_events().unwrap();
    let automatic = events.iter().find(|event| {
        event.event_type == "user_input" && event.payload["origin"] == "automatic_compaction"
    });
    assert_eq!(
        automatic.and_then(|event| event.payload["text"].as_str()),
        Some("continue")
    );
}

#[test]
fn auto_compaction_pending_steering_replaces_continue_and_is_acknowledged_after_persist() {
    let temp = tempfile::TempDir::new().unwrap();
    let (base_url, server) = start_auto_compact_server(
        vec![Ok("first done"), Ok("summary"), Ok("steered done")],
        false,
    );
    let (config, settings, session) = prepare_auto_compact_fixture(&temp, &base_url, 30_000);
    let steering = AgentSteering::new();
    steering
        .try_enqueue("prioritize deterministic tests #git-status".to_string())
        .unwrap();
    let expected = steering.observe_collapsed().unwrap().text;
    let mut sink = AutoCompactSink {
        recall_reserved_on_completed: Some(steering.clone()),
        ..AutoCompactSink::default()
    };

    let output = run_auto_compact_fixture(
        &temp,
        &config,
        settings,
        &session,
        &mut sink,
        Some(steering.clone()),
        None,
    )
    .unwrap();

    let requests = server.join().unwrap().unwrap();
    assert!(sink.recall_reserved_on_completed.is_none());
    assert_eq!(requests.len(), 3);
    let request = String::from_utf8_lossy(&requests[2]);
    assert!(request.contains("prioritize deterministic tests #git-status"));
    assert!(
        request.contains("&lt;context_injections&gt;") || request.contains("<context_injections>")
    );
    assert!(output.text.contains("steered done"));
    assert_eq!(steering.pending_count(), 0);
    assert!(
        !sink
            .events
            .iter()
            .any(|event| matches!(event, OutputEvent::AutomaticUserPrompt { .. }))
    );
    let events = session.read_events().unwrap();
    let persisted = events
        .iter()
        .find(|event| event.event_type == "user_input" && event.payload["origin"] == "steering")
        .and_then(|event| event.payload["text"].as_str())
        .expect("persisted steering");
    assert!(persisted.starts_with(expected.as_str()));
    assert!(persisted.contains("<context_injections>"));
    assert!(sink.events.iter().any(|event| matches!(
        event,
        OutputEvent::SteeringInjected { text } if text == persisted
    )));
}

#[test]
fn auto_compaction_runs_through_mission_control_shared_orchestration() {
    for mode in [
        InvocationMode::MissionControl,
        InvocationMode::LocalAgent,
        InvocationMode::Side,
    ] {
        let temp = tempfile::TempDir::new().unwrap();
        let (base_url, server) = start_auto_compact_server(
            vec![Ok("first done"), Ok("summary"), Ok("continued done")],
            false,
        );
        let (config, settings, session) = prepare_auto_compact_fixture(&temp, &base_url, 30_000);
        let mut sink = AutoCompactSink::default();

        let output = run_auto_compact_fixture_in_mode(
            &temp, &config, settings, &session, &mut sink, None, None, mode,
        )
        .unwrap();

        assert_eq!(server.join().unwrap().unwrap().len(), 3, "{mode:?}");
        assert!(output.text.contains("continued done"), "{mode:?}");
        assert!(sink.events.iter().any(|event| matches!(
            event,
            OutputEvent::AutomaticUserPrompt { text } if text == "continue"
        )));
    }
}

#[test]
fn auto_compaction_is_excluded_for_subagent_invocation_mode() {
    let temp = tempfile::TempDir::new().unwrap();
    let (base_url, server) = start_auto_compact_server(vec![Ok("done")], false);
    let (config, settings, session) = prepare_auto_compact_fixture(&temp, &base_url, 30_000);
    let mut sink = AutoCompactSink::default();

    run_auto_compact_fixture_in_mode(
        &temp,
        &config,
        settings,
        &session,
        &mut sink,
        None,
        None,
        InvocationMode::Subagent,
    )
    .unwrap();

    assert_eq!(server.join().unwrap().unwrap().len(), 1);
    assert!(
        !sink
            .events
            .iter()
            .any(|event| matches!(event, OutputEvent::CompactionTriggered { .. }))
    );
}

#[cfg(unix)]
#[test]
fn auto_compaction_continuation_append_failure_keeps_checkpoint_and_steering_queued() {
    use std::os::unix::fs::PermissionsExt;

    let temp = tempfile::TempDir::new().unwrap();
    let (base_url, server) = start_auto_compact_server(
        vec![Ok("first done"), Ok("summary"), Ok("must not continue")],
        true,
    );
    let (config, settings, session) = prepare_auto_compact_fixture(&temp, &base_url, 30_000);
    let steering = AgentSteering::new();
    steering.try_enqueue("first steering".to_string()).unwrap();
    let mut sink = AutoCompactSink {
        events: Vec::new(),
        cancel_on_completed: None,
        cancel_on_started: None,
        make_session_read_only_on_completed: Some(session.path().to_path_buf()),
        make_session_read_only_on_tool_result: None,
        enqueue_steering_on_completed: Some((steering.clone(), "later steering".to_string())),
        recall_reserved_on_completed: Some(steering.clone()),
    };

    let error = run_auto_compact_fixture(
        &temp,
        &config,
        settings,
        &session,
        &mut sink,
        Some(steering.clone()),
        None,
    )
    .unwrap_err()
    .to_string();
    std::fs::set_permissions(session.path(), std::fs::Permissions::from_mode(0o600)).unwrap();

    assert!(
        error.contains("automatic continuation persistence failed"),
        "{error}"
    );
    assert!(error.contains("new checkpoint remains authoritative"));
    assert!(error.contains("no provider continuation was sent"));
    assert_eq!(server.join().unwrap().unwrap().len(), 2);
    assert_eq!(steering.pending_count(), 2);
    assert_eq!(
        steering.restore_pending_messages(|text| {
            assert_eq!(text, "first steering\nlater steering");
            true
        }),
        Ok(true)
    );
    assert!(sink.events.iter().any(|event| matches!(
        event,
        OutputEvent::Diagnostic { level, message }
            if level == "error"
                && message.contains("new checkpoint remains authoritative")
    )));
    let events = session.read_events().unwrap();
    assert_eq!(events[0].event_type, "compaction");
    assert!(!events.iter().any(|event| {
        event.event_type == "user_input" && event.payload["origin"] == "steering"
    }));
}

#[test]
fn auto_compaction_provider_failure_emits_error_and_sends_no_continuation() {
    let temp = tempfile::TempDir::new().unwrap();
    let (base_url, server) =
        start_auto_compact_server(vec![Ok("first done"), Err("compaction unavailable")], false);
    let (config, settings, session) = prepare_auto_compact_fixture(&temp, &base_url, 30_000);
    let mut sink = AutoCompactSink::default();

    let error = run_auto_compact_fixture(&temp, &config, settings, &session, &mut sink, None, None)
        .unwrap_err()
        .to_string();

    assert!(
            error.starts_with("automatic compaction failed; old primary remains authoritative; no continuation was sent:"),
            "{error}"
        );
    assert_eq!(server.join().unwrap().unwrap().len(), 2);
    assert!(sink.events.iter().any(|event| matches!(
            event,
            OutputEvent::Diagnostic { level, message }
                if level == "error"
                    && message.starts_with("automatic compaction failed; old primary remains authoritative; no continuation was sent:")
        )));
    assert!(!session.read_events().unwrap().iter().any(|event| {
        event.event_type == "user_input" && event.payload["origin"] == "automatic_compaction"
    }));
}

#[test]
fn auto_compaction_resumed_provider_failure_does_not_send_another_continuation() {
    let temp = tempfile::TempDir::new().unwrap();
    let (base_url, server) = start_auto_compact_server(
        vec![
            Ok("first done"),
            Ok("summary"),
            Err("continued request failed"),
            Ok("must not recurse"),
        ],
        true,
    );
    let (config, settings, session) = prepare_auto_compact_fixture(&temp, &base_url, 30_000);
    let mut sink = AutoCompactSink::default();

    let error = run_auto_compact_fixture(&temp, &config, settings, &session, &mut sink, None, None)
        .unwrap_err()
        .to_string();

    assert!(error.contains("continued request failed"), "{error}");
    assert_eq!(server.join().unwrap().unwrap().len(), 3);
    assert!(session.read_events().unwrap().iter().any(|event| {
        event.event_type == "user_input"
            && event.payload["origin"] == "automatic_compaction"
            && event.payload["text"] == "continue"
    }));
}

#[test]
fn auto_compaction_ineffective_reduction_emits_error_and_sends_no_continuation() {
    let temp = tempfile::TempDir::new().unwrap();
    let (base_url, server) =
        start_auto_compact_server(vec![Ok("first done"), Ok("summary")], false);
    let (config, settings, session) = prepare_auto_compact_fixture(&temp, &base_url, 1);
    let mut sink = AutoCompactSink::default();

    let error = run_auto_compact_fixture(&temp, &config, settings, &session, &mut sink, None, None)
        .unwrap_err()
        .to_string();

    let expected = "automatic compaction completed, but projected context remains at or above threshold; new checkpoint remains authoritative; no continuation was sent";
    assert_eq!(error, expected);
    assert_eq!(server.join().unwrap().unwrap().len(), 2);
    assert!(sink.events.iter().any(|event| matches!(
        event,
        OutputEvent::Diagnostic { level, message }
            if level == "error" && message == expected
    )));
    assert!(!session.read_events().unwrap().iter().any(|event| {
        event.event_type == "user_input" && event.payload["origin"] == "automatic_compaction"
    }));
}

#[test]
fn auto_compaction_post_checkpoint_normal_context_overflow_sends_no_continuation() {
    let temp = tempfile::TempDir::new().unwrap();
    let large_summary: &'static str = Box::leak("summary ".repeat(30_000).into_boxed_str());
    let (base_url, server) = start_auto_compact_server(
        vec![Ok("first done"), Ok(large_summary), Ok("must not continue")],
        true,
    );
    let (config, mut settings, session) =
        prepare_auto_compact_fixture_with_history(&temp, &base_url, 1, 1);
    let context = settings.context.as_mut().expect("context settings");
    context.max_tokens = 40_000;
    context.reserve_tokens = 0;
    let mut sink = AutoCompactSink::default();

    let error = run_auto_compact_fixture(&temp, &config, settings, &session, &mut sink, None, None)
        .unwrap_err()
        .to_string();

    assert!(
            error.starts_with("automatic compaction completed, but projected continuation exceeds normal context budget;"),
            "{error}"
        );
    assert!(error.contains("new checkpoint remains authoritative"));
    assert!(error.contains("no provider continuation was sent"));
    assert!(
        error.contains("exceeding threshold 40000 tokens"),
        "{error}"
    );
    assert!(error.chars().count() <= AUTO_COMPACTION_DIAGNOSTIC_MAX_CHARS);
    assert_eq!(server.join().unwrap().unwrap().len(), 2);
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
    assert!(sink.events.iter().any(|event| matches!(
        event,
        OutputEvent::Diagnostic { level, message }
            if level == "error" && message == &error
    )));
    let events = session.read_events().unwrap();
    assert_eq!(events[0].event_type, "compaction");
    assert!(!events.iter().any(|event| {
        event.event_type == "user_input" && event.payload["origin"] == "automatic_compaction"
    }));
}

#[test]
fn auto_compaction_below_threshold_delivers_pending_steering_without_compaction() {
    let temp = tempfile::TempDir::new().unwrap();
    let (base_url, server) =
        start_auto_compact_server(vec![Ok("first done"), Ok("steered done")], false);
    let (config, settings, session) = prepare_auto_compact_fixture(&temp, &base_url, 400_000);
    let steering = AgentSteering::new();
    steering.try_enqueue("keep going".to_string()).unwrap();
    let mut sink = AutoCompactSink::default();

    let output = run_auto_compact_fixture(
        &temp,
        &config,
        settings,
        &session,
        &mut sink,
        Some(steering.clone()),
        None,
    )
    .unwrap();

    assert_eq!(server.join().unwrap().unwrap().len(), 2);
    assert!(output.text.contains("steered done"));
    assert_eq!(steering.pending_count(), 0);
    assert!(
        !sink
            .events
            .iter()
            .any(|event| matches!(event, OutputEvent::CompactionTriggered { .. }))
    );
}

#[test]
fn auto_compaction_cancellation_before_summary_preserves_cancellation_identity() {
    let temp = tempfile::TempDir::new().unwrap();
    let (base_url, server) = start_auto_compact_server(vec![Ok("first done")], false);
    let (config, settings, session) = prepare_auto_compact_fixture(&temp, &base_url, 30_000);
    let cancelled = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let mut sink = AutoCompactSink {
        cancel_on_started: Some(Arc::clone(&cancelled)),
        ..AutoCompactSink::default()
    };

    let error = run_auto_compact_fixture(
        &temp,
        &config,
        settings,
        &session,
        &mut sink,
        None,
        Some(cancelled),
    )
    .unwrap_err();

    assert!(is_run_canceled(&error), "{error}");
    assert_eq!(server.join().unwrap().unwrap().len(), 1);
    assert!(!sink.events.iter().any(|event| matches!(
        event,
        OutputEvent::Diagnostic { level, message }
            if level == "error" && message.contains("automatic compaction failed")
    )));
}

#[test]
fn auto_compaction_cancellation_after_rotation_sends_no_continuation() {
    let temp = tempfile::TempDir::new().unwrap();
    let (base_url, server) =
        start_auto_compact_server(vec![Ok("first done"), Ok("summary")], false);
    let (config, settings, session) = prepare_auto_compact_fixture(&temp, &base_url, 30_000);
    let cancelled = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let mut sink = AutoCompactSink {
        cancel_on_completed: Some(Arc::clone(&cancelled)),
        ..AutoCompactSink::default()
    };

    let error = run_auto_compact_fixture(
        &temp,
        &config,
        settings,
        &session,
        &mut sink,
        None,
        Some(cancelled),
    )
    .unwrap_err()
    .to_string();

    assert!(error.contains("cancel"), "{error}");
    assert_eq!(server.join().unwrap().unwrap().len(), 2);
    assert!(!session.read_events().unwrap().iter().any(|event| {
        event.event_type == "user_input" && event.payload["origin"] == "automatic_compaction"
    }));
}
