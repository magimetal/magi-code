use super::*;

#[test]
fn code_mode_catalog_tracks_settings_and_capability_ceiling() {
    let temp = tempfile::tempdir().unwrap();
    let mut tools = ToolRuntime::new(temp.path()).unwrap();
    let disabled = tool_request_configuration(Some(&tools));
    let baseline = ProviderRequest::new("model", vec![])
        .with_subagents_tool_enabled(disabled.subagents_tool_enabled)
        .with_disabled_tool_names(disabled.disabled_tool_names.into_iter().collect());
    tools.code_mode.enabled = true;
    let enabled = tool_request_configuration(Some(&tools));
    let mut definitions = baseline.tool_definitions_json().as_array().unwrap().clone();
    definitions.push(crate::code_mode::definition());
    assert_eq!(enabled.resolved_catalog, Some(definitions));
    assert!(enabled.dynamic_tool_definitions.is_empty());
    tools.set_tool_enabled("write", false).unwrap();
    tools.code_mode.disabled.push("write".into());
    let ceiling = crate::tools::ToolCeiling::capture(&tools).unwrap();
    let mut narrowed = enabled_tools(temp.path());
    ceiling.apply(&mut narrowed).unwrap();
    let catalog = crate::code_mode::catalog::Catalog(crate::code_mode::catalog::effective_catalog(
        &narrowed,
        crate::code_mode::catalog::ToolCatalogSurface::CodeModeInternal,
    ));
    assert!(catalog.discover("describe", "write").is_null());
    assert_eq!(catalog.discover("describe", "shell")["name"], "bash");
    tools.code_mode.enabled = false;
    assert!(
        !tool_request_configuration(Some(&tools))
            .advertised_tool_names
            .contains("code_mode")
    );
    // Inspection agents inherit settings but must not be offered Code Mode.
    tools.code_mode.enabled = true;
    tools.restrict_to_inspection(true);
    let inspection = tool_request_configuration(Some(&tools));
    assert!(inspection.resolved_catalog.is_none());
    assert!(!inspection.advertised_tool_names.contains("code_mode"));
}

#[cfg(unix)]
#[test]
fn code_mode_discovers_and_calls_compact_hidden_mcp_tools() {
    use std::sync::{Arc, Mutex};
    let temp = tempfile::tempdir().unwrap();
    let mut servers = crate::config::McpServersSettings::new();
    servers.insert(
        "mock".into(),
        crate::config::McpServerConfig::Stdio(crate::config::McpStdioServerConfig {
            cwd: None,
            command: "sh".into(),
            args: vec![format!(
                "{}/tests/fixtures/mcp/mock_stdio_server.sh",
                env!("CARGO_MANIFEST_DIR")
            )],
            env: Default::default(),
            enabled: true,
            timeout: Some(5),
        }),
    );
    let manager = Arc::new(Mutex::new(
        crate::mcp::manager::McpManager::from_settings_strict(&servers, None).unwrap(),
    ));
    let mut settings = crate::config::Settings::default();
    settings.tools.code_mode.enabled = true;
    settings.tools.code_mode.compact_direct_tools = true;
    let tools = ToolRuntime::new_with_full_settings_and_mcp(
        temp.path(),
        crate::config::McPaths::from_root(temp.path().join("mc")),
        settings,
        Some(manager.clone()),
    )
    .unwrap();
    for (name, _) in manager.lock().unwrap().list_tool_definitions() {
        tools.set_tool_enabled(&name.to_string(), false).unwrap();
    }
    let session = crate::sessions::SessionManager::new(temp.path().join("sessions"))
        .create()
        .unwrap();
    let provider = run_batch(
        "const inventory = tools.search('echo'); const name = inventory[0].name; const schema = tools.describe(name); return {schema:schema.parameters, result:tools.call(name,{text:'MCP evidence'})};",
        &tools,
        &session,
        temp.path(),
        &mut CapturingOutputSink::default(),
    );
    assert!(
        !provider.requests()[0]
            .tool_definitions_json()
            .to_string()
            .contains("mcp__mock")
    );
    let events = session.read_events().unwrap();
    let result = events
        .iter()
        .find(|e| e.event_type == "tool_result")
        .unwrap();
    let value: serde_json::Value =
        serde_json::from_str(result.payload["result"]["content"].as_str().unwrap()).unwrap();
    assert_eq!(value["value"]["result"]["success"], true);
    assert_eq!(
        value["value"]["result"]["content"]["content"][0]["text"],
        "MCP evidence"
    );
    manager.lock().unwrap().shutdown();
}

#[test]
fn code_mode_hidden_skill_read_does_not_claim_provider_instruction_coverage() {
    let temp = tempfile::tempdir().unwrap();
    let skill_dir = temp.path().join("skills/example");
    std::fs::create_dir_all(&skill_dir).unwrap();
    let path = skill_dir.join("SKILL.md");
    std::fs::write(&path, "---\nname: example\ndescription: Example workflow\n---\nFollow these example instructions.\n").unwrap();
    let skill = crate::skills::load_skill_descriptor(&path).unwrap();
    let discovery = SkillDiscovery {
        skills: [("example".into(), skill)].into(),
        diagnostics: vec![],
    };
    let tools = enabled_tools(temp.path()).with_skills(&discovery);
    let session = crate::sessions::SessionManager::new(temp.path().join("sessions"))
        .create()
        .unwrap();
    run_batch(
        "tools.call('read',{paths:['skill://example']}); return 'read locally';",
        &tools,
        &session,
        temp.path(),
        &mut CapturingOutputSink::default(),
    );
    let events = session.read_events().unwrap();
    let inner = events
        .iter()
        .find(|e| e.event_type == "code_mode_tool_result")
        .unwrap();
    assert!(
        !inner.payload["result"]["metadata"]["skill_reads"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    let replay = crate::context::build_conversation_replay(Some(&session)).unwrap();
    for item in replay.items {
        if let ProviderConversationItem::ToolResult(result) = item {
            assert!(result.skill_reads.is_empty());
            assert!(!result.output.contains("Follow these example instructions"));
        }
    }
}

#[test]
fn code_mode_results_report_partial_reads_and_find_pagination() {
    let temp = tempfile::tempdir().unwrap();
    for name in ["part-a.txt", "part-b.txt"] {
        std::fs::write(temp.path().join(name), "one\ntwo\n").unwrap();
    }
    let tools = enabled_tools(temp.path());
    let session = crate::sessions::SessionManager::new(temp.path().join("sessions"))
        .create()
        .unwrap();
    run_batch(
        r#"
        const first = tools.call('find',{query:'part-',limit:1});
        const next = tools.call('find',{query:'part-',limit:1,offset:first.content.next_offset});
        const partial = tools.call('read',{paths:['part-a.txt:2+','missing.txt']});
        const full = tools.call('read',{paths:['part-b.txt:1-2']});
        return {first,next,partial,full};
    "#,
        &tools,
        &session,
        temp.path(),
        &mut CapturingOutputSink::default(),
    );
    let events = session.read_events().unwrap();
    let outer = events
        .iter()
        .find(|e| e.event_type == "tool_result")
        .unwrap();
    let value: serde_json::Value =
        serde_json::from_str(outer.payload["result"]["content"].as_str().unwrap()).unwrap();
    let data = &value["value"];
    assert_eq!(data["first"]["content"]["complete"], false);
    assert_eq!(data["first"]["content"]["has_more"], true);
    assert_eq!(data["first"]["content"]["next_offset"], 1);
    assert_eq!(data["next"]["content"]["has_more"], false);
    assert_eq!(data["partial"]["content"]["complete"], false);
    assert_eq!(data["partial"]["content"]["files"][0]["complete"], false);
    assert!(data["partial"]["content"]["files"][1]["error"].is_string());
    assert_eq!(data["full"]["content"]["files"][0]["complete"], true);
}
