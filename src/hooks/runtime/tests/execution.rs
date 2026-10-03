use super::*;

#[cfg(unix)]
#[test]
fn hook_shell_does_not_inherit_credential_env() {
    let temp = tempfile::TempDir::new().unwrap();
    let key = "MAGI_CODE_TEST_ENV_PROBE_HOOK";
    let env = crate::test_support::env::env_lock();
    let _saved_env = env.save(key);
    env.set_var(key, "leaked");
    let runtime = HookRuntime::new(
        temp.path(),
        HookSettings {
            enabled: true,
            before_tool: vec![HookDefinition {
                command: format!("test \"${key}\" = leaked && exit 9 || exit 0"),
                failure_policy: Some(HookFailurePolicy::Fail),
                ..HookDefinition::default()
            }],
            ..HookSettings::default()
        },
        true,
    )
    .unwrap();

    let outcome = runtime.run_before(&call("read", json!({})));

    assert!(matches!(outcome.action, HookAction::Continue));
    assert!(outcome.diagnostics.is_empty(), "{:?}", outcome.diagnostics);
}

#[cfg(unix)]
#[test]
fn hook_runtime_sends_json_on_stdin_and_respects_cwd() {
    let temp = tempfile::TempDir::new().unwrap();
    let settings = HookSettings {
        enabled: true,
        before_tool: vec![HookDefinition {
            label: Some("capture".into()),
            command: "cat > hook.json".into(),
            ..HookDefinition::default()
        }],
        ..HookSettings::default()
    };
    let runtime = HookRuntime::new(temp.path(), settings, true).unwrap();
    let outcome = runtime.run_before(&call("read", json!({"path":"file.txt"})));
    assert!(matches!(outcome.action, HookAction::Continue));
    let written = fs::read_to_string(temp.path().join("hook.json")).unwrap();
    assert!(written.contains("before_tool"));
    assert!(written.contains("read"));
}

#[cfg(unix)]
#[test]
fn cloned_hook_runtime_uses_child_cwd_not_parent_cwd() {
    let parent = tempfile::TempDir::new().unwrap();
    let child = tempfile::TempDir::new().unwrap();
    let settings = HookSettings {
        enabled: true,
        before_tool: vec![HookDefinition {
            label: Some("capture".into()),
            command: "cat > hook.json".into(),
            ..HookDefinition::default()
        }],
        ..HookSettings::default()
    };
    let parent_runtime = HookRuntime::new(parent.path(), settings, true).unwrap();
    let child_runtime = parent_runtime.clone_for_cwd(child.path()).unwrap();

    let outcome = child_runtime.run_before(&call("read", json!({"path":"file.txt"})));

    assert!(matches!(outcome.action, HookAction::Continue));
    assert!(!parent.path().join("hook.json").exists());
    let written = fs::read_to_string(child.path().join("hook.json")).unwrap();
    assert!(written.contains(&child.path().canonicalize().unwrap().display().to_string()));
    assert!(!written.contains(&parent.path().canonicalize().unwrap().display().to_string()));
}

#[cfg(unix)]
#[test]
fn cloned_hook_runtime_preserves_bash_absolute_path_policy() {
    let parent = tempfile::TempDir::new().unwrap();
    let child = tempfile::TempDir::new().unwrap();
    let settings = HookSettings {
        enabled: true,
        before_tool: vec![HookDefinition {
            label: Some("absolute".into()),
            command: "printf nope > /tmp/magi-code-hook-absolute-policy-marker".into(),
            failure_policy: Some(HookFailurePolicy::Warn),
            ..HookDefinition::default()
        }],
        ..HookSettings::default()
    };
    let runtime = HookRuntime::new(parent.path(), settings, false)
        .unwrap()
        .clone_for_cwd(child.path())
        .unwrap();

    let outcome = runtime.run_before(&call("read", json!({"path":"file.txt"})));

    assert!(matches!(outcome.action, HookAction::Continue));
    assert_eq!(outcome.diagnostics.len(), 1);
    assert_eq!(outcome.diagnostics[0].category, HookFailureCategory::Runner);
    assert!(outcome.diagnostics[0].message.contains("absolute path"));
}

#[cfg(unix)]
#[test]
fn cloned_inert_hook_runtime_produces_no_records() {
    let parent = tempfile::TempDir::new().unwrap();
    let child = tempfile::TempDir::new().unwrap();
    let settings = HookSettings {
        enabled: false,
        before_tool: vec![HookDefinition {
            label: Some("disabled".into()),
            command: "cat > should-not-exist".into(),
            ..HookDefinition::default()
        }],
        ..HookSettings::default()
    };
    let runtime = HookRuntime::new(parent.path(), settings, true)
        .unwrap()
        .clone_for_cwd(child.path())
        .unwrap();

    let outcome = runtime.run_before(&call("read", json!({"path":"file.txt"})));

    assert!(matches!(outcome.action, HookAction::Continue));
    assert!(outcome.diagnostics.is_empty());
    assert!(outcome.lifecycle_records.is_empty());
    assert!(!child.path().join("should-not-exist").exists());
}

#[cfg(unix)]
#[test]
fn hook_runtime_rejects_cwd_escape_before_spawn() {
    let temp = tempfile::TempDir::new().unwrap();
    let marker_name = format!(
        "{}-hook-escape-marker",
        temp.path().file_name().unwrap().to_string_lossy()
    );
    let marker = temp.path().parent().unwrap().join(&marker_name);
    let _ = fs::remove_file(&marker);
    let settings = HookSettings {
        enabled: true,
        before_tool: vec![HookDefinition {
            label: Some("escape".into()),
            command: format!("printf spawned > ../{marker_name}"),
            failure_policy: Some(HookFailurePolicy::Warn),
            ..HookDefinition::default()
        }],
        ..HookSettings::default()
    };
    let runtime = HookRuntime::new(temp.path(), settings, true).unwrap();
    let outcome = runtime.run_before(&call("read", json!({"path":"file.txt"})));

    assert!(matches!(outcome.action, HookAction::Continue));
    assert_eq!(outcome.diagnostics[0].category, HookFailureCategory::Runner);
    assert!(
        outcome.diagnostics[0]
            .message
            .contains("cwd-scope preflight"),
        "{}",
        outcome.diagnostics[0].message
    );
    assert!(!marker.exists());
}

#[cfg(unix)]
#[test]
fn hook_output_truncation_is_classified_as_failure() {
    let temp = tempfile::TempDir::new().unwrap();
    let settings = HookSettings {
        enabled: true,
        stdout_max_bytes: 4,
        before_tool: vec![HookDefinition {
            label: Some("loud".into()),
            command: "printf 123456789".into(),
            failure_policy: Some(HookFailurePolicy::Warn),
            ..HookDefinition::default()
        }],
        ..HookSettings::default()
    };
    let runtime = HookRuntime::new(temp.path(), settings, true).unwrap();
    let outcome = runtime.run_before(&call("read", json!({"path":"file.txt"})));
    assert!(matches!(outcome.action, HookAction::Continue));
    assert_eq!(
        outcome.diagnostics[0].category,
        HookFailureCategory::OutputLimit
    );
    assert!(!outcome.diagnostics[0].message.contains("123456789"));
}

#[cfg(unix)]
#[test]
fn successful_hook_cleans_up_background_descendants() {
    let temp = tempfile::TempDir::new().unwrap();
    let settings = HookSettings {
        enabled: true,
        before_tool: vec![HookDefinition {
            label: Some("background".into()),
            command: "(sleep 0.3; printf late > late-marker) &".into(),
            failure_policy: Some(HookFailurePolicy::Warn),
            ..HookDefinition::default()
        }],
        ..HookSettings::default()
    };
    let runtime = HookRuntime::new(temp.path(), settings, true).unwrap();

    let outcome = runtime.run_before(&call("read", json!({"path":"file.txt"})));
    std::thread::sleep(Duration::from_millis(500));

    assert!(matches!(outcome.action, HookAction::Continue));
    assert!(outcome.diagnostics.is_empty(), "{:?}", outcome.diagnostics);
    assert!(
        !temp.path().join("late-marker").exists(),
        "background hook descendant survived successful hook cleanup"
    );
}

#[cfg(unix)]
#[test]
fn hook_timeout_uses_failure_policy() {
    let temp = tempfile::TempDir::new().unwrap();
    let settings = HookSettings {
        enabled: true,
        timeout_seconds: 1,
        before_tool: vec![HookDefinition {
            label: Some("slow".into()),
            command: "sleep 5".into(),
            failure_policy: Some(HookFailurePolicy::Block),
            ..HookDefinition::default()
        }],
        ..HookSettings::default()
    };
    let runtime = HookRuntime::new(temp.path(), settings, true).unwrap();
    let outcome = runtime.run_before(&call("read", json!({"path":"file.txt"})));
    assert!(matches!(outcome.action, HookAction::Block(_)));
}

#[cfg(unix)]
#[test]
fn large_full_payload_to_non_reading_hook_times_out_instead_of_blocking_stdin() {
    let temp = tempfile::TempDir::new().unwrap();
    let script = temp.path().join("hold.sh");
    fs::write(&script, "#!/bin/sh\nsleep 5\n").unwrap();
    let mut permissions = fs::metadata(&script).unwrap().permissions();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        permissions.set_mode(0o755);
    }
    fs::set_permissions(&script, permissions).unwrap();
    let settings = HookSettings {
        enabled: true,
        payload: HookPayloadMode::Full,
        timeout_seconds: 1,
        before_tool: vec![HookDefinition {
            label: Some("non-reader".into()),
            command: "./hold.sh".into(),
            failure_policy: Some(HookFailurePolicy::Block),
            ..HookDefinition::default()
        }],
        ..HookSettings::default()
    };
    let runtime = HookRuntime::new(temp.path(), settings, true).unwrap();
    let start = Instant::now();
    let outcome = runtime.run_before(&call(
        "write",
        json!({"path":"file.txt","content":"x".repeat(256 * 1024)}),
    ));
    assert!(start.elapsed() < Duration::from_secs(3));
    match outcome.action {
        HookAction::Block(diagnostic) => {
            assert!(
                matches!(
                    diagnostic.category,
                    HookFailureCategory::Timeout | HookFailureCategory::Stdin
                ),
                "unexpected category: {:?}",
                diagnostic.category
            );
            assert!(!diagnostic.message.contains(&"x".repeat(128)));
        }
        other => panic!("expected blocking timeout, got {other:?}"),
    }
}

#[test]
fn stdin_error_message_ignores_broken_pipe_and_preserves_other_errors() {
    assert_eq!(
        super::super::stdin_error_message(io::Error::new(io::ErrorKind::BrokenPipe, "closed")),
        None
    );
    assert_eq!(
        super::super::stdin_error_message(io::Error::new(io::ErrorKind::TimedOut, "stalled")),
        Some("stalled".to_string())
    );
}

#[cfg(unix)]
#[test]
fn fast_non_reading_hooks_classify_exit_and_output_without_stdin_failure() {
    for (command, expected_category) in [
        ("exit 0", None),
        ("exit 9", Some(HookFailureCategory::Exit)),
        (
            "printf '%*s' 9000 ''",
            Some(HookFailureCategory::OutputLimit),
        ),
    ] {
        let temp = tempfile::TempDir::new().unwrap();
        let runtime = HookRuntime::new(
            temp.path(),
            HookSettings {
                enabled: true,
                payload: HookPayloadMode::Full,
                timeout_seconds: 1,
                stdout_max_bytes: 1024,
                before_tool: vec![HookDefinition {
                    command: command.into(),
                    failure_policy: Some(HookFailurePolicy::Warn),
                    ..HookDefinition::default()
                }],
                ..HookSettings::default()
            },
            true,
        )
        .unwrap();
        let outcome = runtime.run_before(&call(
            "write",
            json!({"path":"file.txt","content":"x".repeat(256 * 1024)}),
        ));

        match expected_category {
            None => assert!(
                outcome.diagnostics.is_empty(),
                "{command}: {:?}",
                outcome.diagnostics
            ),
            Some(category) => assert_eq!(outcome.diagnostics[0].category, category, "{command}"),
        }
    }
}

#[cfg(unix)]
#[test]
fn non_reading_hook_with_large_stdin_returns_without_join_hang() {
    let temp = tempfile::TempDir::new().unwrap();
    let script = temp.path().join("hold.sh");
    fs::write(&script, "#!/bin/sh\nsleep 5\n").unwrap();
    let mut permissions = fs::metadata(&script).unwrap().permissions();
    use std::os::unix::fs::PermissionsExt;
    permissions.set_mode(0o755);
    fs::set_permissions(&script, permissions).unwrap();
    let runtime = HookRuntime::new(
        temp.path(),
        HookSettings {
            enabled: true,
            payload: HookPayloadMode::Full,
            timeout_seconds: 1,
            before_tool: vec![HookDefinition {
                command: "./hold.sh".into(),
                failure_policy: Some(HookFailurePolicy::Warn),
                ..HookDefinition::default()
            }],
            ..HookSettings::default()
        },
        true,
    )
    .unwrap();

    let start = Instant::now();
    let outcome = runtime.run_before(&call(
        "write",
        json!({"path":"file.txt","content":"x".repeat(256 * 1024)}),
    ));

    assert!(start.elapsed() < Duration::from_secs(3));
    assert!(matches!(outcome.action, HookAction::Continue));
    assert_eq!(outcome.diagnostics.len(), 1);
    assert!(matches!(
        outcome.diagnostics[0].category,
        HookFailureCategory::Timeout | HookFailureCategory::Stdin
    ));
    assert!(!outcome.diagnostics[0].message.contains(&"x".repeat(128)));
}

#[cfg(unix)]
#[test]
fn oversized_full_payload_uses_payload_ref_and_spawns_hook() {
    let temp = tempfile::TempDir::new().unwrap();
    let settings = HookSettings {
        enabled: true,
        payload: HookPayloadMode::Full,
        before_tool: vec![HookDefinition {
            label: Some("large".into()),
            command: "cat > hook.json".into(),
            failure_policy: Some(HookFailurePolicy::Warn),
            ..HookDefinition::default()
        }],
        ..HookSettings::default()
    };
    let runtime = HookRuntime::new(temp.path(), settings, true).unwrap();
    let large = "x".repeat(HOOK_MAX_STDIN_BYTES + 1);
    let outcome = runtime.run_before(&call("write", json!({"path":"file.txt","content":large})));

    assert!(matches!(outcome.action, HookAction::Continue));
    assert!(outcome.diagnostics.is_empty());
    let written = fs::read_to_string(temp.path().join("hook.json")).unwrap();
    assert!(written.len() < HOOK_MAX_STDIN_BYTES);
    assert!(!written.contains(&"x".repeat(128)));
    let payload: Value = serde_json::from_str(&written).unwrap();
    assert_eq!(payload["payload"]["status"], "referenced");
    let ref_path = payload["payload_ref"]["path"].as_str().unwrap();
    assert!(ref_path.contains("magi-code-hook-payloads"));
    assert!(!Path::new(ref_path).exists());
    assert_eq!(payload["request"]["status"], "moved_to_payload_ref");
    assert!(payload["request"]["original_bytes"].as_u64().unwrap() > HOOK_MAX_STDIN_BYTES as u64);
}

#[cfg(unix)]
#[test]
fn oversized_redacted_payload_is_omitted_with_summary_and_spawns_hook() {
    let temp = tempfile::TempDir::new().unwrap();
    let settings = HookSettings {
        enabled: true,
        payload: HookPayloadMode::Redacted,
        before_tool: vec![HookDefinition {
            label: Some("large".into()),
            command: "cat > hook.json".into(),
            failure_policy: Some(HookFailurePolicy::Warn),
            ..HookDefinition::default()
        }],
        ..HookSettings::default()
    };
    let runtime = HookRuntime::new(temp.path(), settings, true).unwrap();
    let large = "x".repeat(HOOK_MAX_STDIN_BYTES + 1);
    let outcome = runtime.run_before(&call("grep", json!({"pattern":large})));

    assert!(matches!(outcome.action, HookAction::Continue));
    assert!(outcome.diagnostics.is_empty());
    let written = fs::read_to_string(temp.path().join("hook.json")).unwrap();
    assert!(written.len() < HOOK_MAX_STDIN_BYTES);
    assert!(!written.contains(&"x".repeat(128)));
    let payload: Value = serde_json::from_str(&written).unwrap();
    assert_eq!(payload["payload_mode"], "redacted");
    assert_eq!(payload["payload"]["status"], "omitted_too_large");
    assert!(payload["payload_ref"].is_null());
    assert_eq!(payload["request"]["status"], "omitted_too_large");
    assert!(payload["payload"]["original_bytes"].as_u64().unwrap() > HOOK_MAX_STDIN_BYTES as u64);
}

#[cfg(unix)]
#[test]
fn oversized_full_payload_ref_envelope_keeps_digest_and_shape() {
    let temp = tempfile::TempDir::new().unwrap();
    let command = "python3 -c 'import hashlib, json, sys; p=json.load(sys.stdin); b=open(p[\"payload_ref\"][\"path\"], \"rb\").read(); json.dump({\"payload_status\":p[\"payload\"][\"status\"],\"request_status\":p[\"request\"][\"status\"],\"bytes\":len(b),\"ref_bytes\":p[\"payload_ref\"][\"bytes\"],\"digest\":\"sha256:\"+hashlib.sha256(b).hexdigest(),\"ref_digest\":p[\"payload_ref\"][\"digest_sha256\"]}, open(\"inspect.json\", \"w\"))'";
    let runtime = HookRuntime::new(
        temp.path(),
        HookSettings {
            enabled: true,
            payload: HookPayloadMode::Full,
            before_tool: vec![HookDefinition {
                command: command.into(),
                ..HookDefinition::default()
            }],
            ..HookSettings::default()
        },
        true,
    )
    .unwrap();

    let outcome = runtime.run_before(&call(
        "write",
        json!({"path":"file.txt","content":"x".repeat(HOOK_MAX_STDIN_BYTES + 1)}),
    ));

    assert!(matches!(outcome.action, HookAction::Continue));
    assert!(outcome.diagnostics.is_empty());
    let inspected: Value =
        serde_json::from_str(&fs::read_to_string(temp.path().join("inspect.json")).unwrap())
            .unwrap();
    assert_eq!(inspected["payload_status"], "referenced");
    assert_eq!(inspected["request_status"], "moved_to_payload_ref");
    assert_eq!(inspected["bytes"], inspected["ref_bytes"]);
    assert_eq!(inspected["digest"], inspected["ref_digest"]);
}

#[cfg(unix)]
#[test]
fn payload_ref_cleanup_failure_surfaces_warning_without_failing_hook() {
    use std::os::unix::fs::PermissionsExt;

    let temp = tempfile::TempDir::new().unwrap();
    fs::create_dir_all(temp.path().join("sessions")).unwrap();
    let settings = HookSettings {
            enabled: true,
            payload: HookPayloadMode::Full,
            before_tool: vec![HookDefinition {
                label: Some("cleanup".into()),
                command: "python3 -c 'import json, os, sys; p=json.load(sys.stdin)[\"payload_ref\"][\"path\"]; open(\"ref_path\", \"w\").write(p); os.chmod(os.path.dirname(p), 0o500)'".into(),
                failure_policy: Some(HookFailurePolicy::Warn),
                ..HookDefinition::default()
            }],
            ..HookSettings::default()
        };
    let runtime = HookRuntime::new(temp.path(), settings, true).unwrap();
    let mut hook_context =
        crate::output::HookContextMetadata::new(crate::output::InvocationMode::Print);
    hook_context.session_id = Some(uuid::Uuid::new_v4().to_string());
    hook_context.session_path = Some(temp.path().join("sessions/session.jsonl"));
    let context = ToolDispatchContext::new_with_hook_context(None, None, hook_context);

    let outcome = runtime.run_before_with_activity(
        &call(
            "write",
            json!({"path":"file.txt","content":"x".repeat(HOOK_MAX_STDIN_BYTES + 1)}),
        ),
        &context,
    );

    let ref_path = temp.path().join("ref_path");
    if let Ok(path) = fs::read_to_string(&ref_path) {
        let payload_path = PathBuf::from(path);
        if let Some(parent) = payload_path.parent() {
            let _ = fs::set_permissions(parent, fs::Permissions::from_mode(0o700));
        }
        let _ = cleanup_payload_ref_path(&payload_path);
    }
    assert!(matches!(outcome.action, HookAction::Continue));
    assert_eq!(outcome.diagnostics.len(), 1);
    assert_eq!(outcome.diagnostics[0].category, HookFailureCategory::Runner);
    assert_eq!(outcome.diagnostics[0].policy, HookFailurePolicy::Warn);
    assert!(
        outcome.diagnostics[0]
            .message
            .contains("hook payload ref cleanup incomplete"),
        "{}",
        outcome.diagnostics[0].message
    );
    assert!(
        !outcome.diagnostics[0]
            .message
            .contains(temp.path().to_string_lossy().as_ref())
    );
}

#[cfg(unix)]
#[test]
fn canceled_hook_phase_cleans_payload_and_records_sanitized_cancellation() {
    let temp = tempfile::TempDir::new().unwrap();
    let session_id = "abc320";
    let session_path = temp.path().join("sessions/session.jsonl");
    fs::create_dir_all(session_path.parent().unwrap()).unwrap();
    let secret = "hook-secret-320";
    let runtime = Arc::new(
        HookRuntime::new(
            temp.path(),
            HookSettings {
                enabled: true,
                payload: HookPayloadMode::Full,
                before_tool: vec![HookDefinition {
                    command: "printf started > hook-started; tail -f /dev/null".into(),
                    payload: Some(HookPayloadMode::Full),
                    timeout_seconds: Some(30),
                    ..HookDefinition::default()
                }],
                ..HookSettings::default()
            },
            true,
        )
        .unwrap(),
    );
    let canceled = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let cancellation = AgentCancellation::new(Arc::clone(&canceled));
    let mut hook_context = HookContextMetadata::new(InvocationMode::Print);
    hook_context.session_id = Some(session_id.into());
    hook_context.session_path = Some(session_path);
    let context = ToolDispatchContext::new_with_hook_context_and_cancellation(
        Some(ActivityId::new("hook-parent")),
        None,
        hook_context,
        cancellation,
    );
    let call = call(
        "write",
        json!({"path":"file.txt","content":format!("{secret}{}", "x".repeat(HOOK_MAX_STDIN_BYTES + 1))}),
    );
    let run_runtime = Arc::clone(&runtime);
    let handle = std::thread::spawn(move || run_runtime.run_before_with_activity(&call, &context));
    let started = temp.path().join("hook-started");
    let payload_root = temp.path().join("sessions/hook-payloads").join(session_id);
    let deadline = Instant::now() + Duration::from_secs(2);
    while (!started.exists()
        || !payload_root
            .read_dir()
            .map(|mut entries| entries.next().is_some())
            .unwrap_or(false))
        && Instant::now() < deadline
    {
        std::thread::yield_now();
    }
    assert!(started.exists(), "hook process did not start");
    let payload_dir = payload_root
        .read_dir()
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let payload_path = payload_dir.join("payload.json");
    assert!(payload_path.is_file());
    canceled.store(true, std::sync::atomic::Ordering::SeqCst);
    let cancel_return = Instant::now();
    let outcome = handle.join().unwrap();
    assert!(cancel_return.elapsed() < Duration::from_secs(2));
    assert!(!payload_path.exists(), "payload ref survived cancellation");
    assert!(outcome.canceled);
    assert!(matches!(outcome.action, HookAction::Continue));
    assert_eq!(outcome.lifecycle_records.len(), 2);
    assert_eq!(
        outcome.lifecycle_records[1].status,
        HookLifecycleStatus::Failed
    );
    assert_eq!(
        outcome.lifecycle_records[1].category,
        Some(HookFailureCategory::Runner)
    );
    assert!(
        !outcome.diagnostics.is_empty(),
        "records={:?}",
        outcome.lifecycle_records
    );
    let text = format!("{:?}", outcome.diagnostics);
    assert!(text.to_lowercase().contains("cancel"), "{text}");
    assert!(!text.contains(secret), "raw secret leaked: {text}");
    assert!(!text.contains("hook-secret"), "raw secret leaked: {text}");
    let lifecycle_text = format!("{:?}", outcome.lifecycle_records);
    assert!(
        !lifecycle_text.contains(secret),
        "raw secret leaked: {lifecycle_text}"
    );
    assert!(
        !lifecycle_text.contains("hook-secret"),
        "raw secret leaked: {lifecycle_text}"
    );
}

#[cfg(unix)]
#[test]
fn canceled_hook_phase_bounds_blocked_stdin_stdout_and_stderr_cleanup() {
    struct BlockingRead(std::sync::mpsc::Receiver<()>);

    impl Read for BlockingRead {
        fn read(&mut self, _buffer: &mut [u8]) -> std::io::Result<usize> {
            let _ = self.0.recv();
            Ok(0)
        }
    }

    let (stdout_release, stdout_block) = std::sync::mpsc::channel();
    let (stderr_release, stderr_block) = std::sync::mpsc::channel();
    let stdout_reader = spawn_blocking_test_pipe_reader(
        BlockingRead(stdout_block),
        64,
        Arc::new(std::sync::atomic::AtomicBool::new(false)),
    );
    let stderr_reader = spawn_blocking_test_pipe_reader(
        BlockingRead(stderr_block),
        64,
        Arc::new(std::sync::atomic::AtomicBool::new(false)),
    );
    let (stdin_release, stdin_block) = std::sync::mpsc::channel();
    let stdin_handle = std::thread::spawn(move || stdin_block.recv().map_err(|_| "stdin blocked"));
    let start = Instant::now();
    let stdout = recv_pipe_reader_with_timeout(stdout_reader);
    let stderr = recv_pipe_reader_with_timeout(stderr_reader);
    assert!(stdout.timed_out && stdout.join_timed_out);
    assert!(stderr.timed_out && stderr.join_timed_out);
    assert!(start.elapsed() < Duration::from_secs(4));
    assert!(!stdin_handle.is_finished());
    stdout_release.send(()).unwrap();
    stderr_release.send(()).unwrap();
    stdin_release.send(()).unwrap();
    assert!(stdin_handle.join().unwrap().is_ok());
}
