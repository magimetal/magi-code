use super::*;
use serde_json::json;

#[test]
fn launch_snapshot_preserves_scoped_discovery_and_independent_tool_permissions() {
    let env = crate::test_support::env::env_lock();
    let _home = env.save("HOME");
    let _provider = env.save("MC_PROVIDER");
    let _model = env.save("MC_MODEL");
    let temp = tempfile::tempdir().unwrap();
    env.set_var("HOME", temp.path());
    env.remove_var("MC_PROVIDER");
    env.remove_var("MC_MODEL");
    let cwd = temp.path().join("project");
    let paths = McPaths::from_root_and_project_dir(temp.path().join("agent-home"), cwd.clone());
    let extra = temp.path().join("extra");
    for dir in [&cwd, &paths.root, &cwd.join(".magi-code"), &extra] {
        std::fs::create_dir_all(dir).unwrap();
    }
    std::fs::write(paths.user_agents.clone(), "global instructions").unwrap();
    std::fs::write(cwd.join("AGENTS.md"), "project instructions").unwrap();
    std::fs::write(extra.join("instructions.md"), "extra instructions").unwrap();
    for (root, label) in [
        (paths.root.join("skills"), "global"),
        (extra.clone(), "additional"),
        (cwd.join(".agents/skills"), "project"),
    ] {
        std::fs::create_dir_all(root.join("shared")).unwrap();
        std::fs::write(
            root.join("shared/SKILL.md"),
            format!("---\nname: shared\ndescription: {label}\n---\n{label}"),
        )
        .unwrap();
    }
    std::fs::create_dir_all(paths.root.join("skills/disabled")).unwrap();
    std::fs::write(
        paths.root.join("skills/disabled/SKILL.md"),
        "---\nname: disabled\ndescription: disabled\n---\nbody",
    )
    .unwrap();
    std::fs::create_dir_all(&paths.primary_agents).unwrap();
    std::fs::write(
        paths.primary_agents.join("selected.md"),
        "---\nname: Synthetic persona\ndescription: Fixture\n---\nSynthetic primary instructions",
    )
    .unwrap();
    std::fs::create_dir_all(&paths.subagents).unwrap();
    std::fs::write(
        paths.subagents.join("disabled-profile.md"),
        "invalid disabled profile",
    )
    .unwrap();
    std::fs::write(paths.settings_file.clone(), serde_json::to_vec(&json!({
        "agent": {"model": {"provider": "fixture", "model": "global-model"},
            "primary_agent": "selected", "subagents": {"disabled": ["disabled-profile"]}},
        "providers": {"custom": {
            "fixture": {"label": "Synthetic", "base_url": "http://127.0.0.1:9/v1"}}},
        "knowledge": {"instructions": {"additional_markdown_paths": [extra.join("instructions.md")]},
            "skills": {"additional_paths": [extra], "disabled": ["disabled"]}},
        "capabilities": {
            "tools": {"disabled": ["write"], "code_mode": {"disabled": ["read"]}}},
    })).unwrap()).unwrap();
    std::fs::write(
        paths.project_settings_file.clone(),
        serde_json::to_vec(&json!({
            "agent": {"model": {"provider": "fixture", "model": "project-model"}}
        }))
        .unwrap(),
    )
    .unwrap();
    let launch =
        LaunchContext::load(cwd.clone(), paths.clone(), CliConfigOverrides::default()).unwrap();
    let policy = StartupPolicy::load(
        &launch.settings,
        &launch.discovered_skills,
        &paths,
        &AgentCancellation::default(),
    )
    .unwrap();
    assert_eq!(launch.config.model.as_deref(), Some("project-model"));
    assert_eq!(policy.selected_primary_agent.as_deref(), Some("selected"));
    assert_eq!(
        policy.primary_agent_discovery.profiles["selected"].prompt,
        "Synthetic primary instructions"
    );
    assert!(
        policy
            .disabled_subagent_profiles
            .contains("disabled-profile")
    );
    assert_eq!(
        launch
            .instructions
            .iter()
            .map(|file| file.content.as_str())
            .collect::<Vec<_>>(),
        [
            "global instructions",
            "project instructions",
            "extra instructions"
        ]
    );
    assert!(launch.discovered_skills.skills.contains_key("disabled"));
    assert!(!policy.skills.skills.contains_key("disabled"));
    assert!(
        policy.skills.skills["shared"]
            .path
            .starts_with(cwd.join(".agents/skills"))
    );
    let tools = crate::tools::ToolRuntime::new_with_full_settings_and_mcp_with_disabled_tools(
        cwd.clone(),
        paths.clone(),
        launch.settings.clone(),
        policy.mcp,
        Arc::new(Mutex::new(policy.disabled_tools)),
    )
    .unwrap()
    .with_skills(&policy.skills);
    assert!(
        !tools
            .dispatch("write", json!({"path": "output.txt", "content": "blocked"}))
            .success
    );
    assert!(!cwd.join("output.txt").exists());
    let result = tools.for_code_mode().dispatch(
        "write",
        json!({"path": "output.txt", "content": "allowed batch write"}),
    );
    assert!(result.success, "{}", result.content);
    assert!(
        tools
            .dispatch("read", json!({"paths": ["output.txt"]}))
            .success
    );
    assert!(
        !tools
            .for_code_mode()
            .dispatch("read", json!({"paths": ["output.txt"]}))
            .success
    );
    // Files changed after admission do not alter either surface's admitted snapshot.
    std::fs::write(paths.project_settings_file, "{}").unwrap();
    assert_eq!(launch.config.model.as_deref(), Some("project-model"));
    assert!(
        !tools
            .dispatch(
                "write",
                json!({"path": "after.txt", "content": "still blocked"})
            )
            .success
    );
    assert!(
        !tools
            .for_code_mode()
            .dispatch("read", json!({"paths": ["output.txt"]}))
            .success
    );
}

#[cfg(unix)]
#[test]
fn approved_mcp_snapshot_preserves_independent_direct_and_code_mode_permissions() {
    let env = crate::test_support::env::env_lock();
    let _home = env.save("HOME");
    let _provider = env.save("MC_PROVIDER");
    let _model = env.save("MC_MODEL");
    let temp = tempfile::tempdir().unwrap();
    env.set_var("HOME", temp.path());
    env.remove_var("MC_PROVIDER");
    env.remove_var("MC_MODEL");
    for direct_disabled in [false, true] {
        let cwd = temp.path().join(format!("project-{direct_disabled}"));
        let paths = McPaths::from_root_and_project_dir(
            temp.path().join(format!("home-{direct_disabled}")),
            cwd.clone(),
        );
        std::fs::create_dir_all(&cwd).unwrap();
        std::fs::create_dir_all(&paths.root).unwrap();
        let source = cwd.join(".mcp.json");
        let log = cwd.join("mcp.log");
        std::fs::write(
            &source,
            serde_json::to_vec(&json!({"mcpServers": {"fixture": {
                "command": "/usr/bin/python3", "args": [concat!(env!("CARGO_MANIFEST_DIR"),
                    "/tests/fixtures/local_agent_mcp.py"), log, "ready"], "enabled": true,
            }}}))
            .unwrap(),
        )
        .unwrap();
        let tool = "mcp__fixture__echo";
        std::fs::write(&paths.settings_file, serde_json::to_vec(&json!({
            "providers": {"custom": {"fixture": {"label": "Synthetic", "base_url": "http://127.0.0.1:9/v1"}}},
            "agent": {"model": {"provider": "fixture", "model": "fixture-model"}},
            "capabilities": {
                "mcp_approvals": {(source.canonicalize().unwrap().to_str().unwrap()): {"fixture": true}},
                "tools": {"disabled": if direct_disabled {vec![tool]} else {vec![]},
                    "code_mode": {"disabled": if direct_disabled {vec![]} else {vec![tool]}}},
            },
        })).unwrap()).unwrap();
        let launch =
            LaunchContext::load(cwd.clone(), paths.clone(), CliConfigOverrides::default()).unwrap();
        let policy = StartupPolicy::load(
            &launch.settings,
            &launch.discovered_skills,
            &paths,
            &AgentCancellation::default(),
        )
        .unwrap();
        let tools = crate::tools::ToolRuntime::new_with_full_settings_and_mcp_with_disabled_tools(
            cwd,
            paths,
            launch.settings,
            policy.mcp.clone(),
            Arc::new(Mutex::new(policy.disabled_tools.clone())),
        )
        .unwrap();
        assert_eq!(tools.dispatch(tool, json!({})).success, !direct_disabled);
        assert_eq!(
            tools.for_code_mode().dispatch(tool, json!({})).success,
            direct_disabled
        );
        drop(tools);
        drop(policy);
        let records = std::fs::read_to_string(log).unwrap();
        assert_eq!(
            records.matches("tools/call").count(),
            1,
            "denied surface reached server"
        );
        assert_eq!(
            records.matches("initialize\"").count(),
            1,
            "duplicate manager"
        );
        let pid = serde_json::from_str::<serde_json::Value>(records.lines().next().unwrap())
            .unwrap()["pid"]
            .as_i64()
            .unwrap() as i32;
        // SAFETY: signal 0 checks existence without sending a signal.
        assert_eq!(
            unsafe { libc::kill(pid, 0) },
            -1,
            "MCP child survived snapshot drop"
        );
        assert_eq!(
            std::io::Error::last_os_error().raw_os_error(),
            Some(libc::ESRCH)
        );
    }
}
