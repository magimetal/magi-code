use super::*;
use crate::{
    cancellation::AgentCancellation,
    config::{McPaths, SettingsScope},
    tools::ToolRuntime,
};
use serde_json::json;
use std::{
    collections::HashSet,
    sync::{Arc, Mutex},
};

#[test]
fn copied_roots_share_workspace_settings_but_not_mcp_approvals_or_file_state() {
    let temp = tempfile::tempdir().unwrap();
    let config_root = temp.path().join("config");
    std::fs::create_dir(&config_root).unwrap();
    let sources = [temp.path().join("alpha__"), temp.path().join("beta")];
    for (index, root) in sources.iter().enumerate() {
        std::fs::create_dir_all(root.join(".agents/skills/shared")).unwrap();
        std::fs::write(
            root.join(".agents/skills/shared/SKILL.md"),
            "---\ndescription: shared helper\n---\nDo work",
        )
        .unwrap();
        std::fs::write(root.join("AGENTS.md"), format!("root-{index} instructions")).unwrap();
        std::fs::write(root.join("file.txt"), format!("root-{index}")).unwrap();
        std::fs::write(
            root.join(".mcp.json"),
            r#"{"mcpServers":{"same":{"command":"true"}}}"#,
        )
        .unwrap();
        std::fs::create_dir(root.join(".magi-code")).unwrap();
        // Copied root-local overrides must not become logical workspace settings.
        std::fs::write(
            root.join(".magi-code/settings.json"),
            r#"{"schema_version":2,"knowledge":{"instructions":{"subdir_discovery":false}}}"#,
        )
        .unwrap();
    }
    std::fs::write(
        config_root.join(".mcp.json"),
        r#"{"mcpServers":{"same":{"command":"true"}}}"#,
    )
    .unwrap();
    let store = WorkspaceStore::for_config_root(&config_root);
    let workspace = store.create_workspace("multi", &sources).unwrap();
    store
        .update_settings(
            &workspace.id,
            json!({"schema_version":2,"knowledge":{"instructions":{"subdir_discovery":true}}})
                .as_object()
                .unwrap()
                .clone(),
        )
        .unwrap();
    let first = store
        .create_isolated_instance(&workspace.id, "first", &AgentCancellation::default())
        .unwrap();
    let second = store
        .create_isolated_instance(&workspace.id, "second", &AgentCancellation::default())
        .unwrap();
    let first_context = store.instance_context(&first).unwrap();
    let second_context = store.instance_context(&second).unwrap();
    let paths = McPaths::from_root_and_project_dir(config_root.clone(), temp.path().to_path_buf())
        .with_instance(first_context.clone());
    let second_paths = paths.clone().with_instance(second_context.clone());
    crate::config::set_model_disabled_for_scope(
        &paths,
        SettingsScope::Project,
        "local/blocked",
        true,
    )
    .unwrap();
    assert!(
        crate::config::disabled_model_ids_from_settings(
            &crate::config::read_settings(&second_paths).unwrap()
        )
        .contains("local/blocked")
    );
    assert!(
        store
            .read_workspace(&workspace.id)
            .unwrap()
            .settings
            .contains_key("providers")
    );
    for root in &first_context.roots {
        assert!(root.copy.join(".magi-code/settings.json").exists());
    }
    let settings = crate::config::read_settings(&paths).unwrap();
    assert!(settings.instructions.subdir_discovery);
    assert_eq!(settings.mcp_servers.len(), 3);
    let root_routes = settings
        .mcp_servers
        .keys()
        .filter(|name| name.as_str() != "global-same")
        .cloned()
        .collect::<Vec<_>>();
    assert_eq!(root_routes.len(), 2);
    assert!(root_routes.iter().all(|route| !route.contains("__")));
    let root_route = settings.mcp_servers.iter().find_map(|(name, server)| {
        matches!(server, crate::config::McpServerConfig::Stdio(config) if config.cwd.as_ref() == Some(&first_context.roots[0].copy))
            .then(|| name.clone())
    }).unwrap();
    crate::config::set_mcp_server_enabled(&paths, &root_route, true).unwrap();
    crate::config::set_mcp_server_enabled(&paths, "global-same", true).unwrap();
    let approved = crate::config::read_settings(&paths).unwrap();
    assert!(approved.mcp_servers[&root_route].enabled());
    assert_eq!(
        approved
            .mcp_servers
            .values()
            .filter(|server| server.enabled())
            .count(),
        2
    );
    let clone_settings = crate::config::read_settings(&second_paths).unwrap();
    assert_eq!(
        clone_settings
            .mcp_servers
            .values()
            .filter(|server| server.enabled())
            .count(),
        1
    );
    assert!(clone_settings.mcp_servers["global-same"].enabled());
    for root in &first_context.roots {
        let source = root
            .source
            .join(".mcp.json")
            .canonicalize()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        if let Some(names) = approved.mcp_approvals.get(&source) {
            assert!(
                names
                    .keys()
                    .all(|name| name.starts_with(&format!("instance:{}/", first.id)))
            );
        }
    }
    #[cfg(unix)]
    {
        let original = first_context.roots[0].source.join(".mcp.json");
        let moved = original.with_file_name("moved-mcp.json");
        std::fs::rename(&original, &moved).unwrap();
        std::os::unix::fs::symlink(&moved, &original).unwrap();
        let changed = crate::config::read_settings(&paths).unwrap();
        assert!(!changed.mcp_servers[&root_route].enabled());
        std::fs::remove_file(&original).unwrap();
        std::fs::rename(&moved, &original).unwrap();
    }
    let replacement = temp.path().join("replacement").join("alpha__");
    std::fs::create_dir_all(&replacement).unwrap();
    std::fs::write(
        replacement.join(".mcp.json"),
        r#"{"mcpServers":{"same":{"command":"true"}}}"#,
    )
    .unwrap();
    store
        .remove_root(&workspace.id, &first_context.roots[0].alias)
        .unwrap();
    store.add_root(&workspace.id, &replacement).unwrap();
    let revised = store
        .create_isolated_instance(&workspace.id, "revised", &Default::default())
        .unwrap();
    let revised_paths = paths
        .clone()
        .with_instance(store.instance_context(&revised).unwrap());
    let revised_settings = crate::config::read_settings(&revised_paths).unwrap();
    assert_eq!(
        revised_settings
            .mcp_servers
            .values()
            .filter(|server| server.enabled())
            .count(),
        1
    );
    assert!(crate::config::read_settings(&paths).unwrap().mcp_servers[&root_route].enabled());
    let too_long = "s".repeat(60);
    let copied_config = first_context.roots[0].copy.join(".mcp.json");
    std::fs::write(
        &copied_config,
        json!({"mcpServers":{too_long:{"command":"true"}}}).to_string(),
    )
    .unwrap();
    assert!(
        crate::config::read_settings(&paths)
            .unwrap_err()
            .to_string()
            .contains("exceeds 64 bytes")
    );
    std::fs::write(
        &copied_config,
        r#"{"mcpServers":{"same":{"command":"true"}}}"#,
    )
    .unwrap();
    let instructions =
        crate::instructions::discover_for_runtime(&paths, &first_context.cwd, &[]).unwrap();
    assert_eq!(
        instructions
            .iter()
            .filter(|file| file.content.contains("instructions"))
            .count(),
        2
    );
    let skills = crate::skills::discover_for_runtime(&paths, &first_context.cwd, &[]);
    assert_eq!(
        skills
            .skills
            .keys()
            .filter(|name| name.ends_with("-shared"))
            .count(),
        2
    );
    assert!(
        skills
            .skills
            .iter()
            .all(|(name, skill)| name == &skill.name)
    );
    let mut settings = approved;
    settings.mcp_servers.clear();
    settings.jev.enabled = false;
    settings.tools.read.absolute_paths = false;
    settings.tools.write.absolute_paths = false;
    settings.tools.hash_edit.absolute_paths = false;
    let tools = ToolRuntime::new_with_full_settings_and_mcp_with_disabled_tools(
        first_context.cwd.clone(),
        paths.clone(),
        settings,
        None,
        Arc::new(Mutex::new(HashSet::new())),
    )
    .unwrap();
    let history = crate::sessions::SessionManager::new(paths.sessions.clone())
        .create()
        .unwrap();
    let checkpoints = crate::checkpoints::CheckpointStore::from_paths(&paths);
    tools
        .set_checkpoint_context(Some(crate::checkpoints::SnapshotContext {
            store: checkpoints.clone(),
            paths: paths.clone(),
            session_id: history.id().to_owned(),
            user_turn: 1,
        }))
        .unwrap();
    for root in &first_context.roots {
        let read = tools.dispatch(
            "read",
            json!({"paths":[root.copy.join("file.txt").to_string_lossy()]}),
        );
        assert!(read.success, "{}", read.content);
        let written = tools.dispatch(
            "write",
            json!({"path":format!("{}/new.txt", root.alias), "content":"edited"}),
        );
        assert!(written.success, "{}", written.content);
        assert!(
            !second_context
                .roots
                .iter()
                .find(|other| other.alias == root.alias)
                .unwrap()
                .copy
                .join("new.txt")
                .exists()
        );
        let clone = tools
            .clone_for_cwd_with_subagent_depth(&root.copy, 1)
            .unwrap();
        for other in &first_context.roots {
            assert!(
                clone
                    .dispatch(
                        "read",
                        json!({"paths":[other.copy.join("file.txt").to_string_lossy()]})
                    )
                    .success
            );
        }
    }
    assert!(
        !tools
            .dispatch("write", json!({"path":"control.txt", "content":"denied"}))
            .success
    );
    assert!(
        !tools
            .dispatch(
                "read",
                json!({"paths":[second_context.roots[0].copy.join("file.txt").to_string_lossy()]})
            )
            .success
    );
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(
            &second_context.roots[0].copy,
            first_context.roots[0].copy.join("escape"),
        )
        .unwrap();
        assert!(!tools.dispatch("write", json!({"path":format!("{}/escape/file.txt", first_context.roots[0].alias), "content":"denied"})).success);
    }
    let records = checkpoints.read_records(history.id()).records;
    assert_eq!(records.len(), 2);
    assert!(
        records
            .iter()
            .all(|record| record.event.cwd == first_context.cwd)
    );
    let plan = checkpoints.plan_rewind(history.id(), &first_context.cwd, 1);
    let execution = checkpoints.execute_plan(&plan, &first_context.cwd);
    assert!(
        execution
            .results
            .iter()
            .all(|result| result.status == crate::checkpoints::RestoreStatus::DeletedCreated),
        "{execution:?}"
    );
    assert!(
        first_context
            .roots
            .iter()
            .all(|root| !root.copy.join("new.txt").exists())
    );
    let mut forged = plan.clone();
    forged.operations[0].relative_path = PathBuf::from("control.txt");
    let denied = checkpoints.execute_plan(&forged, &first_context.cwd);
    assert_eq!(
        denied.results[0].status,
        crate::checkpoints::RestoreStatus::SkipUnavailable
    );
}
