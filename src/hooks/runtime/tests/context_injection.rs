use super::*;

#[cfg(unix)]
#[test]
fn provider_context_injection_parses_enabled_after_hook_stdout() {
    let temp = tempfile::TempDir::new().unwrap();
    write_stdout_hook(
        &temp,
        r#"{"context_items":[{"role":"user","content":"memory note"},{"role":"user","content":"second"}]}"#,
    );
    let runtime = HookRuntime::new(
        temp.path(),
        HookSettings {
            enabled: true,
            provider_context_injection: true,
            after_tool: vec![HookDefinition {
                label: Some("memory".into()),
                command: "cat hook.out".into(),
                ..HookDefinition::default()
            }],
            ..HookSettings::default()
        },
        true,
    )
    .unwrap();
    let context = ToolDispatchContext::new(Some(ActivityId::new("call_1")), None);

    let outcome = runtime.run_after_with_activity(&call("read", json!({})), &result(), &context);

    assert_eq!(outcome.context_items.len(), 2);
    assert_eq!(
        outcome.context_injection_records[0].status.as_str(),
        "success"
    );
    assert!(matches!(
        &outcome.context_items[0],
        ProviderConversationItem::Message(message)
            if message.role == crate::providers::MessageRole::User
                && message.content == "memory note"
    ));
}

#[cfg(unix)]
#[test]
fn provider_context_injection_after_hook_fail_policy_records_hook_failed_without_context() {
    let temp = tempfile::TempDir::new().unwrap();
    write_stdout_hook(
        &temp,
        r#"{"context_items":[{"role":"user","content":"must not inject"}]}"#,
    );
    let runtime = HookRuntime::new(
        temp.path(),
        HookSettings {
            enabled: true,
            provider_context_injection: true,
            after_tool: vec![HookDefinition {
                label: Some("strict-memory".into()),
                command: "cat hook.out; exit 9".into(),
                failure_policy: Some(HookFailurePolicy::Fail),
                ..HookDefinition::default()
            }],
            ..HookSettings::default()
        },
        true,
    )
    .unwrap();
    let context = ToolDispatchContext::new(Some(ActivityId::new("call_1")), None);

    let outcome = runtime.run_after_with_activity(&call("read", json!({})), &result(), &context);

    assert!(matches!(outcome.action, HookAction::Fail(_)));
    assert!(outcome.context_items.is_empty());
    assert_eq!(outcome.context_injection_records.len(), 1);
    assert_eq!(
        outcome.context_injection_records[0].status.as_str(),
        "hook_failed"
    );
}

#[cfg(unix)]
#[test]
fn provider_context_injection_after_hook_preflight_records_hook_failed_without_context() {
    let temp = tempfile::TempDir::new().unwrap();
    let runtime = HookRuntime::new(
            temp.path(),
            HookSettings {
                enabled: true,
                provider_context_injection: true,
                after_tool: vec![HookDefinition {
                    label: Some("escape".into()),
                    command: "printf '{\"context_items\":[{\"role\":\"user\",\"content\":\"must not inject\"}]}' > ../outside".into(),
                    failure_policy: Some(HookFailurePolicy::Fail),
                    ..HookDefinition::default()
                }],
                ..HookSettings::default()
            },
            true,
        )
        .unwrap();
    let context = ToolDispatchContext::new(Some(ActivityId::new("call_1")), None);

    let outcome = runtime.run_after_with_activity(&call("read", json!({})), &result(), &context);

    assert!(matches!(outcome.action, HookAction::Fail(_)));
    assert!(outcome.context_items.is_empty());
    assert_eq!(outcome.context_injection_records.len(), 1);
    assert_eq!(
        outcome.context_injection_records[0].status.as_str(),
        "hook_failed"
    );
}

#[cfg(unix)]
#[test]
fn provider_context_injection_respects_default_and_configured_byte_limits() {
    let exact_default = "x".repeat(4096);
    let default_json =
        serde_json::json!({"context_items":[{"role":"user","content":exact_default}]}).to_string();
    let parsed_default = parse_provider_context_stdout(&default_json, 4096);
    assert_eq!(parsed_default.status.as_str(), "success");
    assert_eq!(parsed_default.byte_count, 4096);

    let temp = tempfile::TempDir::new().unwrap();
    write_stdout_hook(&temp, &default_json);
    let runtime = HookRuntime::new(
        temp.path(),
        HookSettings {
            enabled: true,
            provider_context_injection: true,
            stdout_max_bytes: 8192,
            after_tool: vec![HookDefinition {
                command: "cat hook.out".into(),
                ..HookDefinition::default()
            }],
            ..HookSettings::default()
        },
        true,
    )
    .unwrap();
    let context = ToolDispatchContext::new(Some(ActivityId::new("call_1")), None);
    let outcome = runtime.run_after_with_activity(&call("read", json!({})), &result(), &context);
    assert_eq!(outcome.context_items.len(), 1);
    assert_eq!(outcome.context_injection_records[0].byte_count, 4096);

    let exact_configured = "y".repeat(16384);
    let configured_json =
        serde_json::json!({"context_items":[{"role":"user","content":exact_configured}]})
            .to_string();
    let parsed_configured = parse_provider_context_stdout(&configured_json, 16384);
    assert_eq!(parsed_configured.status.as_str(), "success");
    assert_eq!(parsed_configured.byte_count, 16384);

    write_stdout_hook(&temp, &configured_json);
    let runtime = HookRuntime::new(
        temp.path(),
        HookSettings {
            enabled: true,
            provider_context_injection: true,
            provider_context_max_bytes: 16384,
            stdout_max_bytes: 32768,
            after_tool: vec![HookDefinition {
                command: "cat hook.out".into(),
                ..HookDefinition::default()
            }],
            ..HookSettings::default()
        },
        true,
    )
    .unwrap();
    let outcome = runtime.run_after_with_activity(&call("read", json!({})), &result(), &context);
    assert_eq!(outcome.context_items.len(), 1);
    assert_eq!(outcome.context_injection_records[0].byte_count, 16384);
}

#[cfg(unix)]
#[test]
fn provider_context_injection_ignores_disabled_and_before_hooks() {
    let temp = tempfile::TempDir::new().unwrap();
    write_stdout_hook(
        &temp,
        r#"{"context_items":[{"role":"user","content":"hidden"}]}"#,
    );
    let runtime = HookRuntime::new(
        temp.path(),
        HookSettings {
            enabled: true,
            provider_context_injection: false,
            before_tool: vec![HookDefinition {
                command: "cat hook.out".into(),
                provider_context_injection: Some(true),
                ..HookDefinition::default()
            }],
            after_tool: vec![HookDefinition {
                command: "cat hook.out".into(),
                ..HookDefinition::default()
            }],
            ..HookSettings::default()
        },
        true,
    )
    .unwrap();
    let context = ToolDispatchContext::new(Some(ActivityId::new("call_1")), None);

    let before = runtime.run_before(&call("read", json!({})));
    let after = runtime.run_after_with_activity(&call("read", json!({})), &result(), &context);

    assert!(before.context_items.is_empty());
    assert!(before.context_injection_records.is_empty());
    assert!(after.context_items.is_empty());
    assert!(after.context_injection_records.is_empty());
}

#[test]
fn apply_policy_preserves_context_items_for_continue_policies_only() {
    let temp = tempfile::TempDir::new().unwrap();
    let runtime = HookRuntime::new(temp.path(), HookSettings::default(), true).unwrap();
    let context_items = vec![ProviderConversationItem::Message(ChatMessage::user(
        "keep me",
    ))];
    let base = HookDiagnostic {
        phase: HookPhase::After,
        tool_name: "read".into(),
        label: "warn".into(),
        category: HookFailureCategory::Runner,
        policy: HookFailurePolicy::Warn,
        target_ran: true,
        message: "warn".into(),
    };

    let warn = runtime.apply_policy(
        base.clone(),
        Vec::new(),
        Vec::new(),
        context_items.clone(),
        Vec::new(),
    );
    assert!(matches!(warn.action, HookAction::Continue));
    assert_eq!(warn.context_items.len(), 1);

    let mut block_diagnostic = base;
    block_diagnostic.policy = HookFailurePolicy::Block;
    let block = runtime.apply_policy(
        block_diagnostic,
        Vec::new(),
        Vec::new(),
        context_items,
        Vec::new(),
    );
    assert!(matches!(block.action, HookAction::Block(_)));
    assert!(block.context_items.is_empty());
}

#[test]
fn provider_context_parser_rejects_invalid_shapes_all_or_nothing() {
    for (stdout, status) in [
        ("not json", "invalid_json"),
        (r#"{"context_items":{}}"#, "invalid_shape"),
        (
            r#"{"context_items":[{"role":"assistant","content":"x"}]}"#,
            "unsupported_role",
        ),
        (
            r#"{"context_items":[{"role":"user","content":""}]}"#,
            "empty_content",
        ),
        (
            r#"{"context_items":[{"role":"user","content":"ok"},{"role":"user","content":7}]}"#,
            "invalid_shape",
        ),
    ] {
        let parsed = parse_provider_context_stdout(stdout, 100);
        assert_eq!(parsed.status.as_str(), status);
        assert!(parsed.items.is_empty());
    }

    let over =
        parse_provider_context_stdout(r#"{"context_items":[{"role":"user","content":"éé"}]}"#, 3);
    assert_eq!(over.status.as_str(), "over_limit");
    assert_eq!(over.byte_count, 4);
}

#[test]
fn context_injection_audit_payload_uses_allowlisted_keys_only() {
    let call = call("bash", json!({"command":"echo sk-secret123456789"}));
    let hook = HookDefinition {
        label: Some("secret sk-secret123456789".into()),
        command: "cat hook.out".into(),
        ..HookDefinition::default()
    };
    let record = HookContextInjectionRecord::new(HookContextInjectionRecordInput {
        phase: HookPhase::After,
        call: &call,
        hook: &hook,
        hook_index: 0,
        status: HookContextInjectionStatus::Success,
        item_count: 1,
        byte_count: 4,
        max_bytes: 4096,
    });
    let payload = record.to_session_payload();
    let mut keys = payload
        .as_object()
        .unwrap()
        .keys()
        .cloned()
        .collect::<Vec<_>>();
    keys.sort();

    assert_eq!(
        keys,
        vec![
            "byte_count",
            "hook_index",
            "injection_id",
            "item_count",
            "label",
            "max_bytes",
            "phase",
            "schema_version",
            "status",
            "target_tool",
            "tool_call_id",
        ]
    );
    assert!(!payload.to_string().contains("sk-secret"));
    assert_eq!(payload["tool_call_id"], "call_1");
    assert_eq!(payload["injection_id"], "after_tool:call_1:0");
}

#[test]
fn hook_activity_metadata_is_typed_sanitized_and_excludes_payloads() {
    let secret = "sk-hookSecret123456";
    let call = call(
        "bash",
        json!({
            "command": format!("echo {secret}"),
            "stdout": "hidden stdout",
            "stderr": "hidden stderr",
            "api_key": secret
        }),
    );

    let metadata = hook_activity_metadata(
        HookPhase::Before,
        &call,
        &format!("audit {secret}"),
        ActivityStatus::Failed,
        Some("exit"),
        HookFailurePolicy::Warn,
    );
    let debug = format!("{metadata:?}");

    assert!(metadata.label.contains("before_tool hook"));
    assert!(
        metadata
            .fields
            .iter()
            .any(|(key, value)| key == "phase" && value == "before_tool")
    );
    assert!(
        metadata
            .fields
            .iter()
            .any(|(key, value)| key == "target_tool" && value == "bash")
    );
    assert!(
        metadata
            .fields
            .iter()
            .any(|(key, value)| key == "category" && value == "exit")
    );
    assert!(debug.contains("<redacted>"));
    assert!(!debug.contains(secret));
    assert!(!debug.contains("hidden stdout"));
    assert!(!debug.contains("hidden stderr"));
    assert!(!debug.contains("echo"));
}

#[cfg(unix)]
#[test]
fn after_assistant_hook_fires_and_records_lifecycle() {
    let temp = tempfile::TempDir::new().unwrap();
    let runtime = HookRuntime::new(
        temp.path(),
        message_hook_settings("after_assistant", "true", false, None),
        true,
    )
    .unwrap();
    let context = ToolDispatchContext::new(Some(ActivityId::new("msg_1")), None);

    let outcome = runtime.run_after_assistant("msg_1", "hello world", &context);

    assert!(matches!(outcome.action, HookAction::Continue));
    assert_eq!(outcome.lifecycle_records.len(), 2);
    assert_eq!(outcome.lifecycle_records[0].status.as_str(), "started");
    assert_eq!(outcome.lifecycle_records[1].status.as_str(), "success");
    assert_eq!(
        outcome.lifecycle_records[0].phase.as_str(),
        "after_assistant"
    );
    assert_eq!(outcome.lifecycle_records[0].target_tool, "assistant");
    assert!(outcome.lifecycle_records[0].target_ran);
    assert!(outcome.context_items.is_empty());
}

#[cfg(unix)]
#[test]
fn after_reasoning_hook_fires_and_records_lifecycle() {
    let temp = tempfile::TempDir::new().unwrap();
    let runtime = HookRuntime::new(
        temp.path(),
        message_hook_settings("after_reasoning", "true", false, None),
        true,
    )
    .unwrap();
    let context = ToolDispatchContext::new(Some(ActivityId::new("reasoning_1")), None);

    let outcome = runtime.run_after_reasoning("reasoning_1", "thinking...", &context);

    assert!(matches!(outcome.action, HookAction::Continue));
    assert_eq!(outcome.lifecycle_records.len(), 2);
    assert_eq!(
        outcome.lifecycle_records[0].phase.as_str(),
        "after_reasoning"
    );
    assert_eq!(outcome.lifecycle_records[0].target_tool, "reasoning");
    assert!(outcome.lifecycle_records[0].target_ran);
}

#[cfg(unix)]
#[test]
fn after_assistant_hook_injects_provider_context() {
    let temp = tempfile::TempDir::new().unwrap();
    write_stdout_hook(
        &temp,
        r#"{"context_items":[{"role":"user","content":"memory note"}]}"#,
    );
    let runtime = HookRuntime::new(
        temp.path(),
        message_hook_settings("after_assistant", "cat hook.out", true, None),
        true,
    )
    .unwrap();
    let context = ToolDispatchContext::new(Some(ActivityId::new("msg_1")), None);

    let outcome = runtime.run_after_assistant("msg_1", "assistant text", &context);

    assert_eq!(outcome.context_items.len(), 1);
    assert_eq!(
        outcome.context_injection_records[0].status.as_str(),
        "success"
    );
    assert!(matches!(
        &outcome.context_items[0],
        ProviderConversationItem::Message(message)
            if message.content == "memory note"
    ));
}

#[cfg(unix)]
#[test]
fn after_reasoning_hook_injects_provider_context() {
    let temp = tempfile::TempDir::new().unwrap();
    write_stdout_hook(
        &temp,
        r#"{"context_items":[{"role":"user","content":"steer here"}]}"#,
    );
    let runtime = HookRuntime::new(
        temp.path(),
        message_hook_settings("after_reasoning", "cat hook.out", true, None),
        true,
    )
    .unwrap();
    let context = ToolDispatchContext::new(Some(ActivityId::new("reasoning_1")), None);

    let outcome = runtime.run_after_reasoning("reasoning_1", "thinking", &context);

    assert_eq!(outcome.context_items.len(), 1);
    assert_eq!(
        outcome.context_injection_records[0].status.as_str(),
        "success"
    );
}

#[cfg(unix)]
#[test]
fn after_assistant_hook_without_injection_backward_compat() {
    let temp = tempfile::TempDir::new().unwrap();
    write_stdout_hook(
        &temp,
        r#"{"context_items":[{"role":"user","content":"not injected"}]}"#,
    );
    let runtime = HookRuntime::new(
        temp.path(),
        message_hook_settings("after_assistant", "cat hook.out", false, None),
        true,
    )
    .unwrap();
    let context = ToolDispatchContext::new(Some(ActivityId::new("msg_1")), None);

    let outcome = runtime.run_after_assistant("msg_1", "text", &context);

    assert!(outcome.context_items.is_empty());
    assert!(outcome.context_injection_records.is_empty());
}

#[cfg(unix)]
#[test]
fn after_assistant_hook_fail_policy_fails_and_records_hook_failed() {
    let temp = tempfile::TempDir::new().unwrap();
    write_stdout_hook(
        &temp,
        r#"{"context_items":[{"role":"user","content":"must not inject"}]}"#,
    );
    let runtime = HookRuntime::new(
        temp.path(),
        message_hook_settings(
            "after_assistant",
            "cat hook.out; exit 9",
            true,
            Some(HookFailurePolicy::Fail),
        ),
        true,
    )
    .unwrap();
    let context = ToolDispatchContext::new(Some(ActivityId::new("msg_1")), None);

    let outcome = runtime.run_after_assistant("msg_1", "text", &context);

    assert!(matches!(outcome.action, HookAction::Fail(_)));
    assert!(outcome.context_items.is_empty());
    assert_eq!(
        outcome.context_injection_records[0].status.as_str(),
        "hook_failed"
    );
}

#[test]
fn message_phase_hooks_ignore_include_tools_filter() {
    let settings = HookSettings {
        enabled: true,
        after_assistant: vec![HookDefinition {
            label: Some("no-filter".into()),
            command: "true".into(),
            include_tools: vec!["irrelevant".into()],
            ..HookDefinition::default()
        }],
        ..HookSettings::default()
    };
    assert!(!HookPhase::AfterAssistant.uses_tool_filter());
    assert!(!HookPhase::AfterReasoning.uses_tool_filter());
    assert!(HookPhase::Before.uses_tool_filter());
    assert!(HookPhase::After.uses_tool_filter());
    assert!(!settings.is_default());
}

#[test]
fn config_rejects_block_failure_policy_for_message_phase_hooks() {
    for phase in ["after_assistant", "after_reasoning"] {
        let json = format!(
            r#"{{"enabled":true,"{phase}":[{{"command":"true","failure_policy":"block"}}]}}"#
        );
        let err = serde_json::from_str::<HookSettings>(&json)
            .unwrap_err()
            .to_string();
        assert!(err.contains("block"), "{phase}: {err}");
    }
}

#[test]
fn config_accepts_after_assistant_and_after_reasoning_arrays() {
    let json = r#"{"enabled":true,"after_assistant":[{"command":"true"}],"after_reasoning":[{"command":"true","provider_context_injection":true}]}"#;
    let settings: HookSettings = serde_json::from_str(json).unwrap();
    assert_eq!(settings.after_assistant.len(), 1);
    assert_eq!(settings.after_reasoning.len(), 1);
    assert!(
        settings.after_reasoning[0]
            .provider_context_injection
            .unwrap_or(false)
    );
}

#[test]
fn is_inert_false_when_only_message_phase_hooks_configured() {
    let settings = HookSettings {
        enabled: true,
        after_assistant: vec![HookDefinition {
            command: "true".into(),
            ..HookDefinition::default()
        }],
        ..HookSettings::default()
    };
    let temp = tempfile::TempDir::new().unwrap();
    let runtime = HookRuntime::new(temp.path(), settings, true).unwrap();
    assert!(!runtime.is_inert());
}
