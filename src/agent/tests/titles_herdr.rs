use super::*;

#[test]
fn print_mode_joins_title_generation_before_returning() {
    let completed = Arc::new(AtomicBool::new(false));
    let completed_for_thread = Arc::clone(&completed);
    let mut handle = Some(std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(20));
        completed_for_thread.store(true, Ordering::SeqCst);
    }));

    finish_title_generation_for_mode(&mut handle, InvocationMode::Print);

    assert!(completed.load(Ordering::SeqCst));
    assert!(handle.is_none());
}

#[test]
fn print_mode_title_guard_joins_on_error_path_drop() {
    let completed = Arc::new(AtomicBool::new(false));
    let completed_for_thread = Arc::clone(&completed);
    let handle = Some(std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(20));
        completed_for_thread.store(true, Ordering::SeqCst);
    }));

    {
        let _guard =
            TitleGenerationGuard::new(handle, InvocationMode::Print, AgentCancellation::default());
    }

    assert!(completed.load(Ordering::SeqCst));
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
fn shell_mode_leaves_active_title_generation_non_blocking() {
    let completed = Arc::new(AtomicBool::new(false));
    let completed_for_thread = Arc::clone(&completed);
    let (sender, receiver) = std::sync::mpsc::channel();
    let mut handle = Some(std::thread::spawn(move || {
        receiver.recv().unwrap();
        completed_for_thread.store(true, Ordering::SeqCst);
    }));

    finish_title_generation_for_mode(&mut handle, InvocationMode::Shell);

    assert!(!completed.load(Ordering::SeqCst));
    let handle = handle.take().unwrap();
    sender.send(()).unwrap();
    handle.join().unwrap();
}

#[test]
fn shell_mode_joins_already_finished_title_generation() {
    let mut handle = Some(std::thread::spawn(|| {}));
    while !handle.as_ref().unwrap().is_finished() {
        std::thread::yield_now();
    }

    finish_title_generation_for_mode(&mut handle, InvocationMode::Shell);

    assert!(handle.is_none());
}

#[test]
fn herdr_primary_lifecycle_reports_thinking_tool_done_in_order() {
    let temp = tempfile::TempDir::new().unwrap();
    std::fs::write(temp.path().join("file.txt"), "file text").unwrap();
    let provider = ScriptedProvider::new(vec![
        vec![read_call("herdr_read"), ProviderEvent::Done],
        vec![
            ProviderEvent::TextDelta("done".to_string()),
            ProviderEvent::Done,
        ],
    ]);
    let tools = ToolRuntime::new(temp.path()).unwrap();
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
    let (reporter, lines) = crate::herdr::HerdrReporter::new_for_test();

    agent
        .run_print_with_tools_streaming_output_cancellable(
            &provider,
            AgentRunRequest {
                prompt: "read file",
                tools: Some(&tools),
                hooks: None,
                session: None,
                cwd: temp.path(),
                output_sink: None,
                cancellation: AgentCancellation::default(),
                session_title_job: None,
                semantic_progress_timeout: None,
                invocation_mode: InvocationMode::Print,
                agent_id: None,
                herdr_reporter: Some(reporter),
            },
        )
        .unwrap();

    assert_eq!(
        herdr_statuses(&lines),
        vec![
            (
                "working".to_string(),
                "thinking".to_string(),
                "magi-code: thinking".to_string(),
            ),
            (
                "working".to_string(),
                "tool".to_string(),
                "magi-code: running read".to_string(),
            ),
            (
                "idle".to_string(),
                "done".to_string(),
                "magi-code: done".to_string(),
            ),
        ]
    );
}

#[test]
fn herdr_subagent_invocation_reports_nothing_even_with_parent_reporter() {
    let temp = tempfile::TempDir::new().unwrap();
    let provider = ScriptedProvider::new(vec![vec![
        ProviderEvent::TextDelta("child done".to_string()),
        ProviderEvent::Done,
    ]]);
    let tools = ToolRuntime::new(temp.path()).unwrap();
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
    let (reporter, lines) = crate::herdr::HerdrReporter::new_for_test();

    agent
        .run_print_with_tools_streaming_output_cancellable(
            &provider,
            AgentRunRequest {
                prompt: "child task",
                tools: Some(&tools),
                hooks: None,
                session: None,
                cwd: temp.path(),
                output_sink: None,
                cancellation: AgentCancellation::default(),
                session_title_job: None,
                semantic_progress_timeout: None,
                invocation_mode: InvocationMode::Subagent,
                agent_id: None,
                herdr_reporter: Some(reporter),
            },
        )
        .unwrap();

    assert!(lines.lock().unwrap().is_empty());
}
