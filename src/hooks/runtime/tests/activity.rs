use super::*;

#[cfg(unix)]
#[test]
fn hook_activity_is_quiet_when_disabled_or_hidden() {
    let temp = tempfile::TempDir::new().unwrap();
    let (context, events) = collect_activity_context();
    let call = call("read", json!({"path":"file.txt"}));
    let hook = HookDefinition {
        label: Some("quiet".into()),
        command: "true".into(),
        ..HookDefinition::default()
    };

    let hidden = HookRuntime::new(
        temp.path(),
        HookSettings {
            enabled: true,
            show_in_tui: false,
            before_tool: vec![hook.clone()],
            ..HookSettings::default()
        },
        true,
    )
    .unwrap();
    let outcome = hidden.run_before_with_activity(&call, &context);
    assert!(matches!(outcome.action, HookAction::Continue));
    assert_eq!(hook_event_count(&events), 0);

    let disabled = HookRuntime::new(
        temp.path(),
        HookSettings {
            enabled: false,
            show_in_tui: true,
            before_tool: vec![hook],
            ..HookSettings::default()
        },
        true,
    )
    .unwrap();
    let outcome = disabled.run_before_with_activity(&call, &context);
    assert!(matches!(outcome.action, HookAction::Continue));
    assert_eq!(hook_event_count(&events), 0);
}

#[cfg(unix)]
#[test]
fn visible_successful_hooks_emit_start_and_success_without_diagnostic() {
    let temp = tempfile::TempDir::new().unwrap();
    let (context, events) = collect_activity_context();
    let runtime = HookRuntime::new(
        temp.path(),
        HookSettings {
            enabled: true,
            show_in_tui: true,
            before_tool: vec![HookDefinition {
                label: Some("audit-before".into()),
                command: "true".into(),
                ..HookDefinition::default()
            }],
            after_tool: vec![HookDefinition {
                label: Some("audit-after".into()),
                command: "true".into(),
                ..HookDefinition::default()
            }],
            ..HookSettings::default()
        },
        true,
    )
    .unwrap();
    let call = call("read", json!({"path":"file.txt"}));
    let result = ToolResult {
        tool_name: "read".to_string(),
        success: true,
        content: "ok".to_string(),
        metadata: json!({}),
        display: crate::tools::ToolResultDisplay::default(),
    };

    let before = runtime.run_before_with_activity(&call, &context);
    let after = runtime.run_after_with_activity(&call, &result, &context);
    assert!(before.diagnostics.is_empty());
    assert!(after.diagnostics.is_empty());
    assert_eq!(before.lifecycle_records.len(), 2);
    assert_eq!(
        before.lifecycle_records[0].status,
        HookLifecycleStatus::Started
    );
    assert_eq!(
        before.lifecycle_records[1].status,
        HookLifecycleStatus::Success
    );
    assert_eq!(after.lifecycle_records.len(), 2);
    assert_eq!(
        after.lifecycle_records[0].status,
        HookLifecycleStatus::Started
    );
    assert_eq!(
        after.lifecycle_records[1].status,
        HookLifecycleStatus::Success
    );

    let events = events.lock().unwrap();
    assert_eq!(events.len(), 4);
    assert!(matches!(
        &events[0],
        ActivityEvent::Started {
            parent_id: Some(parent_id),
            kind: ActivityKind::Hook,
            status: ActivityStatus::Running,
            metadata,
            ..
        } if parent_id.as_str() == "tool-parent"
            && metadata.fields.iter().any(|(key, value)| key == "phase" && value == "before_tool")
    ));
    assert!(matches!(
        &events[1],
        ActivityEvent::Finished {
            status: ActivityStatus::Success,
            metadata: Some(metadata),
            ..
        } if metadata.fields.iter().any(|(key, value)| key == "status" && value == "success")
    ));
    assert!(matches!(
        &events[2],
        ActivityEvent::Started { metadata, .. }
            if metadata.fields.iter().any(|(key, value)| key == "phase" && value == "after_tool")
    ));
    assert!(matches!(
        &events[3],
        ActivityEvent::Finished {
            status: ActivityStatus::Success,
            ..
        }
    ));
}

#[cfg(unix)]
#[test]
fn hidden_successful_hooks_emit_lifecycle_without_activity_or_diagnostic() {
    let temp = tempfile::TempDir::new().unwrap();
    let (context, events) = collect_activity_context();
    let runtime = HookRuntime::new(
        temp.path(),
        HookSettings {
            enabled: true,
            show_in_tui: false,
            before_tool: vec![HookDefinition {
                label: Some("audit-before".into()),
                command: "true".into(),
                ..HookDefinition::default()
            }],
            ..HookSettings::default()
        },
        true,
    )
    .unwrap();

    let outcome =
        runtime.run_before_with_activity(&call("read", json!({"path":"file.txt"})), &context);

    assert!(matches!(outcome.action, HookAction::Continue));
    assert!(outcome.diagnostics.is_empty());
    assert_eq!(hook_event_count(&events), 0);
    assert_eq!(outcome.lifecycle_records.len(), 2);
    assert_eq!(
        outcome.lifecycle_records[0].status,
        HookLifecycleStatus::Started
    );
    assert_eq!(
        outcome.lifecycle_records[1].status,
        HookLifecycleStatus::Success
    );
    assert_eq!(outcome.lifecycle_records[1].label, "audit-before");
    assert_eq!(outcome.lifecycle_records[1].target_tool, "read");
}

#[cfg(unix)]
#[test]
fn failed_hook_lifecycle_records_policy_and_sanitized_message() {
    let temp = tempfile::TempDir::new().unwrap();
    let secret = "sk-hookSecret123456";
    let runtime = HookRuntime::new(
        temp.path(),
        HookSettings {
            enabled: true,
            show_in_tui: false,
            before_tool: vec![HookDefinition {
                label: Some(format!("audit {secret}")),
                command: "exit 9".into(),
                failure_policy: Some(HookFailurePolicy::Ignore),
                ..HookDefinition::default()
            }],
            ..HookSettings::default()
        },
        true,
    )
    .unwrap();

    let outcome = runtime.run_before(&call("bash", json!({"command": format!("echo {secret}")})));

    assert!(matches!(outcome.action, HookAction::Continue));
    assert!(outcome.diagnostics.is_empty());
    assert_eq!(outcome.lifecycle_records.len(), 2);
    let failed = &outcome.lifecycle_records[1];
    assert_eq!(failed.status, HookLifecycleStatus::Failed);
    assert_eq!(failed.policy, HookFailurePolicy::Ignore);
    assert_eq!(failed.category, Some(HookFailureCategory::Exit));
    let payload = failed.to_session_payload();
    let payload_text = payload.to_string();
    assert!(payload_text.contains("<redacted>"));
    assert!(!payload_text.contains(secret));
    assert!(payload.get("command").is_none());
    assert!(payload.get("stdout").is_none());
    assert!(payload.get("stderr").is_none());
    assert!(payload.get("request").is_none());
    assert!(payload.get("result").is_none());
}
#[cfg(unix)]
#[test]
fn visible_failed_hook_emits_failed_activity_with_category_and_policy() {
    let temp = tempfile::TempDir::new().unwrap();
    let (context, events) = collect_activity_context();
    let runtime = HookRuntime::new(
        temp.path(),
        HookSettings {
            enabled: true,
            show_in_tui: true,
            before_tool: vec![HookDefinition {
                label: Some("failer".into()),
                command: "exit 7".into(),
                failure_policy: Some(HookFailurePolicy::Warn),
                ..HookDefinition::default()
            }],
            ..HookSettings::default()
        },
        true,
    )
    .unwrap();

    let outcome =
        runtime.run_before_with_activity(&call("read", json!({"path":"file.txt"})), &context);
    assert_eq!(outcome.diagnostics.len(), 1);
    assert!(matches!(outcome.action, HookAction::Continue));

    let events = events.lock().unwrap();
    assert_eq!(events.len(), 2);
    assert!(matches!(
        events[0],
        ActivityEvent::Started {
            kind: ActivityKind::Hook,
            ..
        }
    ));
    assert!(matches!(
        &events[1],
        ActivityEvent::Finished {
            status: ActivityStatus::Failed,
            metadata: Some(metadata),
            ..
        } if metadata.fields.iter().any(|(key, value)| key == "category" && value == "exit")
            && metadata.fields.iter().any(|(key, value)| key == "policy" && value == "warn")
    ));
}
