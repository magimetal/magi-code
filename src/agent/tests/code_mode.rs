mod inventory;
mod lifecycle;
use super::*;

fn enabled_tools(path: &std::path::Path) -> ToolRuntime {
    let mut settings = crate::config::ToolSettings::default();
    settings.code_mode.enabled = true;
    settings.code_mode.compact_direct_tools = true;
    ToolRuntime::new_with_settings(path, settings).unwrap()
}

fn run_batch(
    source: &str,
    tools: &ToolRuntime,
    session: &crate::sessions::Session,
    cwd: &std::path::Path,
    sink: &mut CapturingOutputSink,
) -> ScriptedProvider {
    let provider = ScriptedProvider::new(vec![
        vec![
            tool_call("batch", "code_mode", json!({"code": source})),
            done(),
        ],
        text_done("Batch inspected."),
    ]);
    AgentSession::new("model", &[], &SkillDiscovery::default())
        .run_print_with_tools_streaming_output_cancellable(
            &provider,
            AgentRunRequest {
                tools: Some(tools),
                session: Some(session),
                output_sink: Some(sink),
                ..run_request("Use tools to perform the batch", cwd)
            },
        )
        .unwrap();
    provider
}

#[test]
fn code_mode_permissions_are_independent_and_preserve_delegation_restrictions() {
    let temp = tempfile::tempdir().unwrap();
    let session = crate::sessions::SessionManager::new(temp.path().join("sessions"))
        .create()
        .unwrap();
    let mut tools = enabled_tools(temp.path());
    tools.set_tool_enabled("write", false).unwrap();
    tools.code_mode.disabled.push("read".into());
    let ceiling = crate::tools::ToolCeiling::capture(&tools).unwrap();
    ceiling.apply(&mut tools).unwrap();
    assert!(tools.is_tool_disabled("write"));
    assert!(!tools.is_tool_disabled("read"));
    run_batch(
        r#"
        if (tools.describe('read') !== null) throw new Error('read should be disabled');
        const result = tools.call('write', {path:'code-mode-only.txt',content:'written'});
        if (!result.success) throw new Error(JSON.stringify(result));
        return result;
    "#,
        &tools,
        &session,
        temp.path(),
        &mut CapturingOutputSink::default(),
    );
    assert_eq!(
        std::fs::read_to_string(temp.path().join("code-mode-only.txt")).unwrap(),
        "written"
    );

    let restricted = tools
        .clone_for_cwd_with_subagent_depth_and_additional_disabled_tools(
            temp.path(),
            1,
            &std::collections::HashSet::from(["write".to_string()]),
        )
        .unwrap();
    assert!(restricted.for_code_mode().is_tool_disabled("write"));
    let mut narrowed = enabled_tools(temp.path());
    tools.code_mode.disabled.push("shell".into());
    let ceiling = crate::tools::ToolCeiling::capture(&tools).unwrap();
    ceiling.apply(&mut narrowed).unwrap();
    assert!(!narrowed.is_tool_disabled("bash"));
    assert!(narrowed.for_code_mode().is_tool_disabled("shell"));
}

#[test]
fn code_mode_batches_hidden_tools_and_replays_only_parent_with_mutations() {
    let temp = tempfile::tempdir().unwrap();
    let session = crate::sessions::SessionManager::new(temp.path().join("sessions"))
        .create()
        .unwrap();
    let tools = enabled_tools(temp.path());
    let mut sink = CapturingOutputSink::default();
    let provider = run_batch(
        r#"
        const inventory = tools.list();
        if (inventory.some(t => t.name === 'code_mode' || t.name === 'magi_control')) throw Error('unsafe inventory');
        const written = tools.call('write', {path:'example.txt',content:'old value\n'});
        if (!written.success) return written;
        const source = tools.call('read', {paths:['example.txt']});
        const header = source.content.files[0].text.split('\n')[0];
        const edited = tools.call('hash_edit', {input:header+'\nSWAP 1:\n+new value'});
        const found = tools.call('find', {query:'example.txt', limit:10});
        return {edited:edited.success, files:found.content.files, complete:found.content.complete};
    "#,
        &tools,
        &session,
        temp.path(),
        &mut sink,
    );
    assert_eq!(
        std::fs::read_to_string(temp.path().join("example.txt")).unwrap(),
        "new value\n"
    );
    let events = session.read_events().unwrap();
    assert_eq!(
        events
            .iter()
            .filter(|event| event.event_type == "tool_call")
            .count(),
        1
    );
    assert_eq!(
        events
            .iter()
            .filter(|event| event.event_type == "code_mode_tool_call")
            .count(),
        4
    );
    assert_eq!(
        events
            .iter()
            .filter(|event| event.event_type == "code_mode_tool_result")
            .count(),
        4
    );
    let outer = events
        .iter()
        .find(|event| event.event_type == "tool_result")
        .unwrap();
    let value: serde_json::Value =
        serde_json::from_str(outer.payload["result"]["content"].as_str().unwrap()).unwrap();
    assert_eq!(value["value"]["edited"], true, "{value}");
    assert_eq!(value["execution"]["inner_calls"], 4);
    assert!(
        !outer.payload["result"]["content"]
            .as_str()
            .unwrap()
            .contains("old value")
    );
    assert_eq!(
        sink.outputs
            .iter()
            .filter(|event| matches!(event, OutputEvent::ToolResult { .. }))
            .count(),
        1
    );
    assert!(sink.activities.iter().any(|event| matches!(event, ActivityEvent::Started { parent_id: Some(parent), .. } if parent.as_str() == "batch")));
    assert!(
        sink.activities
            .iter()
            .any(|event| matches!(event, ActivityEvent::ToolResultDetail { .. }))
    );
    let requests = provider.requests();
    let (call, result) = sink
        .outputs
        .iter()
        .find_map(|event| match event {
            OutputEvent::ToolResult { call, result, .. } => Some((call, result)),
            _ => None,
        })
        .unwrap();
    let detail = crate::output::tool_display::tool_activity_detail(
        call,
        result,
        "code_mode",
        ActivityStatus::Success,
    );
    assert_eq!(
        detail.metadata["code_mode_response_token_estimate"],
        crate::context::estimate_text_tokens(&requests[1].tool_results()[0].output)
    );
    let definitions = requests[0].tool_definitions_json();
    let names: Vec<_> = definitions
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|d| d["name"].as_str())
        .collect();
    assert!(names.contains(&"code_mode") && names.contains(&"read"));
    assert!(!names.contains(&"write") && !names.contains(&"find"));
    let replay = crate::context::build_conversation_replay(Some(&session)).unwrap();
    assert_eq!(
        replay
            .items
            .iter()
            .filter(|item| matches!(item, ProviderConversationItem::ToolResult(_)))
            .count(),
        1
    );
    let mut effects = crate::sessions::effects::ExecutionEffects::default();
    for event in &events {
        effects.observe_tool_result(event);
    }
    let evidence = serde_json::to_value(effects).unwrap();
    assert_eq!(evidence["mutation_calls"], 2, "{evidence}");
}

#[test]
fn code_mode_reports_partial_actions_after_caught_call_limit() {
    let temp = tempfile::tempdir().unwrap();
    let session = crate::sessions::SessionManager::new(temp.path().join("sessions"))
        .create()
        .unwrap();
    let mut tools = enabled_tools(temp.path());
    tools.code_mode.limits.max_inner_calls = 1;
    run_batch(
        r#"
        tools.call('write',{path:'kept.txt',content:'committed'});
        try { tools.call('write',{path:'denied.txt',content:'never'}); } catch (_) {}
        try { tools.call('write',{path:'also-denied.txt',content:'never'}); } catch (_) {}
        return 'success';
    "#,
        &tools,
        &session,
        temp.path(),
        &mut CapturingOutputSink::default(),
    );
    assert!(temp.path().join("kept.txt").exists());
    assert!(!temp.path().join("denied.txt").exists());
    assert!(!temp.path().join("also-denied.txt").exists());
    let events = session.read_events().unwrap();
    let outer = events
        .iter()
        .find(|event| event.event_type == "tool_result")
        .unwrap();
    assert_eq!(outer.payload["result"]["success"], false);
    let failure: serde_json::Value =
        serde_json::from_str(outer.payload["result"]["content"].as_str().unwrap()).unwrap();
    assert!(
        failure["error"]
            .as_str()
            .unwrap()
            .contains("inner calls limit exceeded")
    );
    assert!(failure["error"].as_str().unwrap().contains("maximum 1"));
    assert!(
        failure["recovery"]
            .as_str()
            .unwrap()
            .contains("new, smaller Code Mode call")
    );
    assert_eq!(
        outer.payload["result"]["metadata"]["code_mode_execution"]["successful"],
        1
    );
    // Simulate loss of the parent result and turn completion after a durable inner edit.
    let prefix: Vec<_> = events
        .into_iter()
        .take_while(|event| event.event_type != "tool_result")
        .collect();
    let replay = crate::context::build_conversation_replay_from_events(session.id(), &prefix);
    let text = format!("{:?}", replay.items);
    assert!(
        text.contains("Code Mode recovery") && text.contains("kept.txt"),
        "{text}"
    );
    assert!(
        !replay
            .items
            .iter()
            .any(|item| matches!(item, ProviderConversationItem::ToolResult(_)))
    );
    run_batch(
        "const before = tools.budget(); tools.call('write', {path:'continued.txt',content:'remaining work'}); return before;",
        &tools,
        &session,
        temp.path(),
        &mut CapturingOutputSink::default(),
    );
    let events = session.read_events().unwrap();
    let continued = events
        .iter()
        .rev()
        .find(|event| event.event_type == "tool_result")
        .unwrap();
    assert_eq!(continued.payload["result"]["success"], true);
    let continued: serde_json::Value =
        serde_json::from_str(continued.payload["result"]["content"].as_str().unwrap()).unwrap();
    assert_eq!(continued["value"]["inner_calls"]["remaining"], 1);
    assert_eq!(continued["value"]["result_bytes"]["used"], 0);
    assert_eq!(continued["value"]["batch_history_bytes"]["used"], 0);
    assert_eq!(
        std::fs::read_to_string(temp.path().join("continued.txt")).unwrap(),
        "remaining work"
    );
}

#[test]
fn code_mode_respects_disabled_tools_and_direct_only_control() {
    let temp = tempfile::tempdir().unwrap();
    let session = crate::sessions::SessionManager::new(temp.path().join("sessions"))
        .create()
        .unwrap();
    let mut tools = enabled_tools(temp.path());
    for name in ["write", "bash", "find"] {
        tools.set_tool_enabled(name, false).unwrap();
    }
    tools.code_mode.disabled = vec!["write".into(), "shell".into(), "find".into()];
    run_batch(
        r#"
        const names = tools.list().map(t => t.name);
        const denied = ['write','bash','shell','find','code_mode','magi_control'];
        return denied.map(name => ({name, listed:names.includes(name), description:tools.describe(name), result:tools.call(name,{})}));
    "#,
        &tools,
        &session,
        temp.path(),
        &mut CapturingOutputSink::default(),
    );
    let events = session.read_events().unwrap();
    let outer = events
        .iter()
        .find(|event| event.event_type == "tool_result")
        .unwrap();
    let value: serde_json::Value =
        serde_json::from_str(outer.payload["result"]["content"].as_str().unwrap()).unwrap();
    for entry in value["value"].as_array().unwrap() {
        assert_eq!(entry["listed"], false);
        assert!(entry["description"].is_null());
        assert_eq!(entry["result"]["success"], false);
    }
    assert_eq!(value["execution"]["recoverable_failures"], 6);
    assert_eq!(
        events
            .iter()
            .filter(|event| event.event_type == "code_mode_tool_call")
            .count(),
        6
    );
    assert_eq!(
        events
            .iter()
            .filter(|event| event.event_type == "code_mode_tool_result")
            .count(),
        6
    );
    // Unavailable inner calls were never dispatched -> no shell evidence.
    let effects = crate::sessions::effects::ExecutionEffects::from_events(session.id(), &events);
    assert_eq!(serde_json::to_value(effects).unwrap()["shell_calls"], 0);

    // Inspection agents inherit settings but cannot run batches even when called by name.
    let inspection_session = crate::sessions::SessionManager::new(temp.path().join("inspect"))
        .create()
        .unwrap();
    let mut inspection = enabled_tools(temp.path());
    inspection.restrict_to_inspection(true);
    run_batch(
        "return tools.call('read', {paths:['x']});",
        &inspection,
        &inspection_session,
        temp.path(),
        &mut CapturingOutputSink::default(),
    );
    let events = inspection_session.read_events().unwrap();
    let outer = events
        .iter()
        .find(|event| event.event_type == "tool_result")
        .unwrap();
    assert_eq!(outer.payload["result"]["success"], false);
    assert!(
        !events
            .iter()
            .any(|event| event.event_type == "code_mode_tool_call")
    );
}

#[test]
fn code_mode_script_failure_explains_error_and_preserves_completed_edits() {
    let temp = tempfile::tempdir().unwrap();
    let tools = enabled_tools(temp.path());
    let session = crate::sessions::SessionManager::new(temp.path().join("sessions"))
        .create()
        .unwrap();
    let provider = run_batch(
        "tools.call('write', {path:'kept.txt', content:'done'}); throw new Error('expected three files');",
        &tools,
        &session,
        temp.path(),
        &mut CapturingOutputSink::default(),
    );
    assert_eq!(
        std::fs::read_to_string(temp.path().join("kept.txt")).unwrap(),
        "done"
    );
    assert!(provider.requests()[1].conversation_items().iter().any(|item| matches!(item,
        ProviderConversationItem::ToolResult(result) if !result.success && result.output.contains("expected three files"))));
    let replay = crate::context::build_conversation_replay(Some(&session)).unwrap();
    assert!(replay.items.iter().any(|item| matches!(item,
        ProviderConversationItem::ToolResult(result) if result.output.contains("expected three files"))));
}

#[test]
fn code_mode_budget_guides_checkpoints_and_resets_between_calls() {
    let temp = tempfile::tempdir().unwrap();
    let session = crate::sessions::SessionManager::new(temp.path().join("sessions"))
        .create()
        .unwrap();
    let mut tools = enabled_tools(temp.path());
    tools.code_mode.limits.max_inner_calls = 2;
    let source = r#"
        const before = tools.budget();
        let completed = 0;
        while (tools.budget().inner_calls.remaining > 1) {
            const result = tools.call('write', {path:'work.txt', content:'done'});
            if (!result.success) return result;
            completed++;
        }
        tools.call('write', {path:'checkpoint.txt', content:JSON.stringify({completed})});
        const after = tools.budget();
        return {before, after, completed};
    "#;
    let provider = ScriptedProvider::new(vec![
        vec![
            tool_call("first", "code_mode", json!({"code":source})),
            done(),
        ],
        vec![
            tool_call("second", "code_mode", json!({"code":source})),
            done(),
        ],
        text_done("Checkpoints saved."),
    ]);
    AgentSession::new("model", &[], &SkillDiscovery::default())
        .run_print_with_tools_streaming_output_cancellable(
            &provider,
            AgentRunRequest {
                tools: Some(&tools),
                session: Some(&session),
                ..run_request("Save work and checkpoints in two batches", temp.path())
            },
        )
        .unwrap();
    let events = session.read_events().unwrap();
    let results: Vec<_> = events
        .iter()
        .filter(|event| event.event_type == "tool_result")
        .map(|event| {
            assert_eq!(event.payload["result"]["success"], true);
            serde_json::from_str::<serde_json::Value>(
                event.payload["result"]["content"].as_str().unwrap(),
            )
            .unwrap()
        })
        .collect();
    assert_eq!(results.len(), 2);
    for result in &results {
        let value = &result["value"];
        assert_eq!(value["completed"], 1);
        assert_eq!(value["before"]["inner_calls"]["remaining"], 2);
        assert_eq!(value["after"]["inner_calls"]["remaining"], 0);
        assert_eq!(value["before"]["result_bytes"]["used"], 0);
        assert_eq!(value["before"]["batch_history_bytes"]["used"], 0);
        assert!(
            value["after"]["batch_history_bytes"]["used"]
                .as_u64()
                .unwrap()
                > 0
        );
        assert_eq!(result["execution"]["inner_calls"], 2);
    }
    assert!(
        results[1]["value"]["before"]["session_history_bytes"]["used"]
            .as_u64()
            .unwrap()
            > results[0]["value"]["after"]["session_history_bytes"]["used"]
                .as_u64()
                .unwrap()
    );
    assert_eq!(
        std::fs::read_to_string(temp.path().join("checkpoint.txt")).unwrap(),
        "{\"completed\":1}"
    );
    crate::context::build_conversation_replay(Some(&session)).unwrap();
}
