use super::*;

#[cfg(unix)]
#[test]
fn payload_ref_rejects_symlink_root() {
    use std::os::unix::fs::symlink;

    let temp = tempfile::TempDir::new().unwrap();
    let target = temp.path().join("target");
    fs::create_dir(&target).unwrap();
    let root = temp.path().join("magi-code-hook-payloads");
    symlink(&target, &root).unwrap();
    let runtime = HookRuntime::new(temp.path(), HookSettings::default(), true).unwrap();

    let error = runtime
        .write_payload_ref_for_test("{}", root)
        .unwrap_err()
        .to_string();

    assert!(error.contains("symlink"), "{error}");
}

#[test]
fn versioned_payload_includes_context_and_affected_paths() {
    let settings = HookSettings::default();
    let hook = HookDefinition {
        label: Some("audit".into()),
        command: "true".into(),
        ..HookDefinition::default()
    };
    let payload = build_payload(
        Path::new("/tmp"),
        HookPhase::Before,
        &hook,
        &call("write", json!({"path":"notes.txt","content":"hello"})),
        None,
        &settings,
    );

    assert_eq!(payload["schema"], HOOK_SCHEMA);
    assert_eq!(payload["schema_version"], HOOK_SCHEMA_VERSION);
    assert_eq!(payload["context"]["invocation_mode"], "print");
    assert_eq!(payload["context"]["subagent"], false);
    assert_eq!(payload["affected_paths"][0]["path"], "notes.txt");
    assert_eq!(payload["affected_paths"][0]["kind"], "write_target");
    assert_eq!(payload["affected_paths"][0]["source"], "request.path");
    assert_eq!(payload["payload"]["status"], "inline");
    assert!(payload["payload_ref"].is_null());
    assert_eq!(payload["request"]["content"]["redacted"], true);
}

#[test]
fn affected_paths_include_read_paths_array_and_cap_entries() {
    let temp = tempfile::TempDir::new().unwrap();
    let cwd = temp.path();
    for name in ["a.txt", "b.txt"] {
        fs::write(cwd.join(name), name).unwrap();
    }

    let paths = affected_paths_from_args(
        cwd,
        "read",
        json!({"paths":["a.txt", 7, "b.txt"]}),
        HookPathPolicies::default(),
    );

    assert_eq!(paths.as_array().unwrap().len(), 2);
    assert_eq!(paths[0]["path"], "a.txt");
    assert_eq!(paths[0]["source"], "request.paths");
    assert_eq!(paths[1]["path"], "b.txt");

    for index in 0..(MAX_AFFECTED_PATHS + 3) {
        fs::write(cwd.join(format!("{index}.txt")), "x").unwrap();
    }
    let many = (0..(MAX_AFFECTED_PATHS + 3))
        .map(|index| json!(format!("{index}.txt")))
        .collect::<Vec<_>>();
    let capped = affected_paths_from_args(
        cwd,
        "read",
        json!({"paths": many}),
        HookPathPolicies::default(),
    );
    assert_eq!(capped.as_array().unwrap().len(), MAX_AFFECTED_PATHS);
}

#[test]
fn affected_paths_read_path_fallback_still_works() {
    let temp = tempfile::TempDir::new().unwrap();
    fs::write(temp.path().join("single.txt"), "x").unwrap();

    let paths = affected_paths_from_args(
        temp.path(),
        "read",
        json!({"path":"single.txt"}),
        HookPathPolicies::default(),
    );

    assert_eq!(paths.as_array().unwrap().len(), 1);
    assert_eq!(paths[0]["path"], "single.txt");
    assert_eq!(paths[0]["source"], "request.paths");
}

#[test]
fn affected_paths_are_allowlisted_and_do_not_parse_bash() {
    let temp = tempfile::TempDir::new().unwrap();
    fs::write(temp.path().join("file.txt"), "hello").unwrap();
    let settings = HookSettings::default();
    let hook = HookDefinition {
        label: Some("audit".into()),
        command: "true".into(),
        ..HookDefinition::default()
    };
    let read_payload = build_payload(
        temp.path(),
        HookPhase::Before,
        &hook,
        &call("read", json!({"path":"file.txt"})),
        None,
        &settings,
    );
    assert_eq!(read_payload["affected_paths"][0]["kind"], "read_target");

    let fffind_payload = build_payload(
        temp.path(),
        HookPhase::Before,
        &hook,
        &call("fffind", json!({"query":"file", "path":"."})),
        None,
        &settings,
    );
    assert_eq!(fffind_payload["affected_paths"][0]["kind"], "read_target");
    assert_eq!(
        fffind_payload["affected_paths"][0]["source"],
        "request.path"
    );

    let list_files_payload = build_payload(
        temp.path(),
        HookPhase::Before,
        &hook,
        &call("list_files", json!({"path":"."})),
        None,
        &settings,
    );
    assert_eq!(
        list_files_payload["affected_paths"][0]["kind"],
        "read_target"
    );
    assert_eq!(
        list_files_payload["affected_paths"][0]["source"],
        "request.path"
    );

    let bash_payload = build_payload(
        temp.path(),
        HookPhase::Before,
        &hook,
        &call("bash", json!({"command":"cat file.txt"})),
        None,
        &settings,
    );
    assert!(
        bash_payload["affected_paths"]
            .as_array()
            .unwrap()
            .is_empty()
    );

    let escape_payload = build_payload(
        temp.path(),
        HookPhase::Before,
        &hook,
        &call("write", json!({"path":"../outside.txt","content":"x"})),
        None,
        &settings,
    );
    assert!(
        escape_payload["affected_paths"]
            .as_array()
            .unwrap()
            .is_empty()
    );
}

#[test]
fn affected_paths_include_allowed_absolute_tool_paths() {
    let temp = tempfile::TempDir::new().unwrap();
    let cwd = temp.path().join("cwd");
    let outside = temp.path().join("outside");
    fs::create_dir_all(&cwd).unwrap();
    fs::create_dir_all(&outside).unwrap();
    let read_target = outside.join("read.txt");
    fs::write(&read_target, "read").unwrap();

    let policies = HookPathPolicies::default();
    let read_paths = affected_path_values(&cwd, "read", &read_target, policies);
    let ffgrep_paths = affected_path_values(&cwd, "ffgrep", &outside, policies);
    let fffind_paths = affected_path_values(&cwd, "fffind", &outside, policies);
    let list_files_paths = affected_path_values(&cwd, "list_files", &outside, policies);
    let write_paths = affected_path_values(&cwd, "write", &outside.join("new.txt"), policies);

    assert_eq!(
        read_paths[0]["path"],
        read_target.canonicalize().unwrap().display().to_string()
    );
    assert_eq!(
        ffgrep_paths[0]["path"],
        outside.canonicalize().unwrap().display().to_string()
    );
    assert_eq!(
        fffind_paths[0]["path"],
        outside.canonicalize().unwrap().display().to_string()
    );
    assert_eq!(
        list_files_paths[0]["path"],
        outside.canonicalize().unwrap().display().to_string()
    );
    assert_eq!(list_files_paths[0]["kind"], "read_target");
    assert_eq!(list_files_paths[0]["source"], "request.path");
    assert_eq!(
        write_paths[0]["path"],
        outside.join("new.txt").display().to_string()
    );
    assert_eq!(write_paths[0]["kind"], "write_target");
}

#[test]
fn affected_paths_omit_disallowed_absolute_tool_paths() {
    let temp = tempfile::TempDir::new().unwrap();
    let cwd = temp.path().join("cwd");
    let outside = temp.path().join("outside");
    fs::create_dir_all(&cwd).unwrap();
    fs::create_dir_all(&outside).unwrap();
    let read_target = outside.join("read.txt");
    fs::write(&read_target, "read").unwrap();
    let policies = HookPathPolicies {
        read_absolute_paths: false,
        write_absolute_paths: false,
        grep_absolute_paths: false,
        find_absolute_paths: false,
        list_files_absolute_paths: false,
    };

    assert!(affected_path_values(&cwd, "read", &read_target, policies)[0].is_null());
    assert!(affected_path_values(&cwd, "ffgrep", &outside, policies)[0].is_null());
    assert!(affected_path_values(&cwd, "fffind", &outside, policies)[0].is_null());
    assert!(affected_path_values(&cwd, "list_files", &outside, policies)[0].is_null());
    assert!(affected_path_values(&cwd, "write", &outside.join("new.txt"), policies)[0].is_null());
}

#[cfg(unix)]
#[test]
fn affected_paths_omit_targets_under_symlink_parent_escape() {
    use std::os::unix::fs::symlink;

    let temp = tempfile::TempDir::new().unwrap();
    let cwd = temp.path().join("cwd");
    let outside = temp.path().join("outside");
    fs::create_dir_all(&cwd).unwrap();
    fs::create_dir_all(&outside).unwrap();
    symlink(&outside, cwd.join("link")).unwrap();
    let policies = HookPathPolicies {
        write_absolute_paths: false,
        ..HookPathPolicies::default()
    };

    let write_paths = affected_path_values(&cwd, "write", Path::new("link/new.txt"), policies);
    assert!(write_paths.as_array().unwrap().is_empty());
}

#[test]
fn hook_runtime_uses_caller_tool_path_options_for_affected_paths() {
    let temp = tempfile::TempDir::new().unwrap();
    let cwd = temp.path().join("cwd");
    let outside = temp.path().join("outside");
    fs::create_dir_all(&cwd).unwrap();
    fs::create_dir_all(&outside).unwrap();
    let target = outside.join("file.txt");
    fs::write(&target, "outside").unwrap();
    let settings = HookSettings {
        enabled: true,
        before_tool: vec![HookDefinition {
            label: Some("capture".into()),
            command: "cat > hook.json".into(),
            include_tools: vec!["read".into()],
            ..HookDefinition::default()
        }],
        ..HookSettings::default()
    };
    let mut tool_settings = ToolSettings::default();
    tool_settings.read.absolute_paths = false;
    let runtime = HookRuntime::new_with_tool_settings(&cwd, settings, &tool_settings).unwrap();

    let outcome = runtime.run_before(&call("read", json!({"path": target.display().to_string()})));

    assert!(matches!(outcome.action, HookAction::Continue));
    let written = fs::read_to_string(cwd.join("hook.json")).unwrap();
    let payload: Value = serde_json::from_str(&written).unwrap();
    assert!(payload["affected_paths"].as_array().unwrap().is_empty());
}

#[test]
fn explicit_hook_context_serializes_metadata() {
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
    let mut hook_context =
        crate::output::HookContextMetadata::new(crate::output::InvocationMode::MissionControl);
    hook_context.session_id = Some("session-1".into());
    hook_context.session_path = Some(temp.path().join("sessions/session-1.jsonl"));
    hook_context.provider_id = Some("provider-a".into());
    hook_context.model_id = Some("model-a".into());
    hook_context.agent_id = Some("tars".into());
    hook_context.turn_id = Some("turn-7".into());
    hook_context.message_id = Some("message-9".into());
    let context = ToolDispatchContext::new_with_hook_context(
        Some(ActivityId::new("tool-parent")),
        None,
        hook_context,
    );

    let outcome =
        runtime.run_before_with_activity(&call("read", json!({"path":"file.txt"})), &context);

    assert!(matches!(outcome.action, HookAction::Continue));
    let written = fs::read_to_string(temp.path().join("hook.json")).unwrap();
    let payload: Value = serde_json::from_str(&written).unwrap();
    assert_eq!(payload["context"]["session_id"], "session-1");
    assert_eq!(payload["context"]["provider_id"], "provider-a");
    assert_eq!(payload["context"]["model_id"], "model-a");
    assert_eq!(payload["context"]["agent_id"], "tars");
    assert_eq!(payload["context"]["invocation_mode"], "mission_control");
    assert_eq!(payload["context"]["turn_id"], "turn-7");
    assert_eq!(payload["context"]["message_id"], "message-9");
}

#[test]
fn payload_ref_root_rejects_invalid_session_id_segment() {
    let temp = tempfile::TempDir::new().unwrap();
    let mut hook_context =
        crate::output::HookContextMetadata::new(crate::output::InvocationMode::Print);
    hook_context.session_id = Some("../escape".into());
    hook_context.session_path = Some(temp.path().join("sessions/session.jsonl"));
    let context = ToolDispatchContext::new_with_hook_context(None, None, hook_context);

    let root = payload_ref_root(Some(&context)).unwrap();

    assert!(root.starts_with(temp.path().join("sessions/hook-payloads")));
    assert!(root.ends_with("no-session"));
    assert!(
        !root
            .components()
            .any(|component| matches!(component, Component::ParentDir))
    );
}

#[test]
fn payload_ref_root_accepts_valid_uuid_session_id() {
    let temp = tempfile::TempDir::new().unwrap();
    let session_id = uuid::Uuid::new_v4().to_string();
    let mut hook_context =
        crate::output::HookContextMetadata::new(crate::output::InvocationMode::Print);
    hook_context.session_id = Some(session_id.clone());
    hook_context.session_path = Some(temp.path().join("sessions/session.jsonl"));
    let context = ToolDispatchContext::new_with_hook_context(None, None, hook_context);

    let root = payload_ref_root(Some(&context)).unwrap();

    assert_eq!(
        root,
        temp.path().join("sessions/hook-payloads").join(session_id)
    );
}

#[test]
fn redacted_payload_omits_sensitive_fields_and_command_bodies() {
    let settings = HookSettings::default();
    let hook = HookDefinition {
        label: Some("audit".into()),
        command: "true".into(),
        ..HookDefinition::default()
    };
    let call = call(
        "bash",
        json!({
            "command":"echo sk-secret Authorization: Bearer abcdefghijklmnop",
            "api_key":"sk-test-secret",
            "accountId":"acct-secret"
        }),
    );
    let payload = build_payload(
        Path::new("/tmp"),
        HookPhase::Before,
        &hook,
        &call,
        None,
        &settings,
    );
    let text = payload.to_string();
    assert!(text.contains("<redacted>"));
    assert!(text.contains("redacted"));
    assert!(!text.contains("sk-test-secret"));
    assert!(!text.contains("acct-secret"));
    assert!(!text.contains("Bearer abcdefghijklmnop"));
    assert!(!text.contains("echo sk-secret"));
}

#[test]
fn full_payload_opt_in_includes_original_arguments() {
    let settings = HookSettings {
        payload: HookPayloadMode::Redacted,
        ..HookSettings::default()
    };
    let hook = HookDefinition {
        label: Some("trusted".into()),
        command: "true".into(),
        payload: Some(HookPayloadMode::Full),
        ..HookDefinition::default()
    };
    let call = call(
        "write",
        json!({"path":"a.txt","content":"secret file content"}),
    );
    let payload = build_payload(
        Path::new("/tmp"),
        HookPhase::Before,
        &hook,
        &call,
        None,
        &settings,
    );
    assert_eq!(payload["request"]["content"], "secret file content");
}
