use serde::Serialize;

use crate::config::{
    CliConfigOverrides, EffectiveConfig, HookSettings, McPaths,
    settings_storage::{
        ensure_settings_schema_files as ensure_settings_schema_files_storage,
        insert_default_schema_ref_if_absent, merge_local_settings_json, read_merged_settings_json,
        read_settings_json_or_empty, settings_path_for_scope, update_settings_json,
    },
};

use super::{
    core::{AppearanceSettings, SessionSettings, Settings, SettingsListKind, SettingsScope},
    tools::ToolSettings,
    validation::validate_settings,
    wire::SettingsDocument,
};

#[cfg(test)]
pub(crate) fn ensure_settings_schema_files(paths: &McPaths) -> anyhow::Result<()> {
    ensure_settings_schema_files_and_load(paths).map(|_| ())
}

fn ensure_settings_schema_files_and_load(
    paths: &McPaths,
) -> anyhow::Result<Option<(serde_json::Value, SettingsDocument, SessionSettings)>> {
    let schema = serde_json::to_string_pretty(&schemars::schema_for!(Settings))?;
    ensure_settings_schema_files_storage(paths, schema.as_bytes(), |raw| {
        parse_settings_document_with_session_settings(raw.clone())
    })
    .map(|loaded| {
        loaded.map(|(raw, (document, session_settings))| (raw, document, session_settings))
    })
}

#[cfg(test)]
pub(crate) fn load_config_with_settings(
    paths: McPaths,
    cli: CliConfigOverrides,
) -> anyhow::Result<(
    EffectiveConfig,
    Settings,
    AppearanceSettings,
    SessionSettings,
)> {
    let (document, session_settings) = read_settings_document_with_session_settings(&paths)?;
    let config = EffectiveConfig::from_loaded_settings(paths, cli, document.settings.clone())?;
    Ok((
        config,
        document.settings,
        document.appearance,
        session_settings,
    ))
}

pub(crate) fn load_startup_config_with_settings(
    paths: McPaths,
    cli: CliConfigOverrides,
) -> anyhow::Result<(
    EffectiveConfig,
    Settings,
    AppearanceSettings,
    SessionSettings,
)> {
    let prepared = ensure_settings_schema_files_and_load(&paths)?;
    let local_path = paths
        .local_settings_file
        .as_ref()
        .filter(|path| path.exists())
        .unwrap_or(&paths.project_settings_file);
    let (document, session_settings) = match prepared {
        Some((_global_raw, document, session_settings)) if !local_path.exists() => {
            (document, session_settings)
        }
        Some((global_raw, _, _)) => {
            let raw = merge_local_settings_json(&paths, global_raw)?;
            let (document, session_settings) = parse_settings_document_with_session_settings(raw)?;
            (document, session_settings)
        }
        None => read_settings_document_with_session_settings(&paths)?,
    };
    let config = EffectiveConfig::from_loaded_settings(paths, cli, document.settings.clone())?;
    Ok((
        config,
        document.settings,
        document.appearance,
        session_settings,
    ))
}

pub(crate) fn read_settings(paths: &McPaths) -> anyhow::Result<Settings> {
    read_settings_document(paths).map(|document| document.settings)
}

#[cfg(test)]
pub(super) fn read_settings_with_session_settings(
    paths: &McPaths,
) -> anyhow::Result<(Settings, SessionSettings)> {
    read_settings_document_with_session_settings(paths)
        .map(|(document, session_settings)| (document.settings, session_settings))
}

pub(crate) fn read_settings_document(paths: &McPaths) -> anyhow::Result<SettingsDocument> {
    read_settings_document_with_session_settings(paths).map(|(document, _)| document)
}

pub(super) fn read_settings_document_with_session_settings(
    paths: &McPaths,
) -> anyhow::Result<(SettingsDocument, SessionSettings)> {
    let raw = read_merged_settings_json(paths)?;
    let (document, session_settings) = parse_settings_document_with_session_settings(raw)?;
    Ok((document, session_settings))
}

fn parse_settings_document_with_session_settings(
    raw: serde_json::Value,
) -> anyhow::Result<(SettingsDocument, SessionSettings)> {
    let session_settings = raw
        .get("sessions")
        .cloned()
        .map(serde_json::from_value)
        .transpose()?
        .unwrap_or_default();
    let document = SettingsDocument::from_value(raw)?;
    validate_settings(&document.settings)?;
    Ok((document, session_settings))
}

#[cfg(test)]
pub(crate) fn write_settings(paths: &McPaths, settings: &Settings) -> anyhow::Result<()> {
    validate_settings(settings)?;
    update_settings_json(paths, SettingsScope::Global, |raw| {
        update_raw_from_settings(raw, settings, SettingsScope::Global)
    })
}

pub(crate) fn update_settings_preserving_unknown_top_level_fields(
    paths: &McPaths,
    mutate: impl FnOnce(&mut Settings),
) -> anyhow::Result<()> {
    update_settings_for_scope_preserving_unknown_top_level_fields(
        paths,
        SettingsScope::Global,
        mutate,
    )
}

pub(crate) fn read_settings_for_scope(
    paths: &McPaths,
    scope: SettingsScope,
) -> anyhow::Result<Settings> {
    let raw = read_settings_json_or_empty(&settings_path_for_scope(paths, scope))?;
    let settings: Settings = serde_json::from_value(raw)?;
    validate_settings(&settings)?;
    Ok(settings)
}

pub(crate) fn update_settings_for_scope_preserving_unknown_top_level_fields(
    paths: &McPaths,
    scope: SettingsScope,
    mutate: impl FnOnce(&mut Settings),
) -> anyhow::Result<()> {
    update_settings_json(paths, scope, |raw| {
        let mut settings: Settings = serde_json::from_value(raw.clone())?;
        mutate(&mut settings);
        validate_settings(&settings)?;
        update_raw_from_settings(raw, &settings, scope)
    })
}

pub(super) fn update_raw_from_settings(
    raw: &mut serde_json::Value,
    settings: &Settings,
    scope: SettingsScope,
) -> anyhow::Result<()> {
    let fast =
        group_value_preserving_unknowns_except(raw, "fast", &settings.fast, KNOWN_FAST_KEYS)?;
    let openai_codex = group_value_preserving_unknowns_except(
        raw,
        "openai_codex",
        &settings.openai_codex,
        KNOWN_OPENAI_CODEX_KEYS,
    )?;
    let openai_responses = group_value_preserving_unknowns_except(
        raw,
        "openai_responses",
        &settings.openai_responses,
        KNOWN_OPENAI_RESPONSES_KEYS,
    )?;
    let selected_model = serde_json::to_value(&settings.selected_model)?;
    let custom = serde_json::to_value(&settings.custom_providers)?;
    let mcp_servers = serde_json::to_value(&settings.mcp_servers)?;
    let lsp = serde_json::to_value(&settings.lsp)?;
    let session_titles = serde_json::to_value(&settings.session_titles)?;
    let compaction = serde_json::to_value(&settings.compaction)?;
    let context = serde_json::to_value(&settings.context)?;
    let tools = tools_value_preserving_unknowns(raw, &settings.tools)?;
    let hooks = hooks_value_preserving_unknowns(raw, &settings.hooks)?;
    let preserve_default_hooks = settings.hooks.is_default() && hooks_has_unknown_fields(raw);
    let instructions = serde_json::to_value(&settings.instructions)?;
    let skills = serde_json::to_value(&settings.skills)?;
    let subagents = serde_json::to_value(&settings.subagents)?;
    let models = serde_json::to_value(&settings.models)?;
    let integrations = serde_json::to_value(&settings.integrations)?;
    let tui = serde_json::to_value(&settings.tui)?;
    let provider_stream = serde_json::to_value(&settings.provider_stream)?;
    let ttsr = serde_json::to_value(&settings.ttsr)?;
    let selected_primary_agent = serde_json::to_value(&settings.selected_primary_agent)?;
    let preserve_fast = raw_group_has_unknown_fields(raw, "fast", KNOWN_FAST_KEYS);
    let preserve_openai_codex =
        raw_group_has_unknown_fields(raw, "openai_codex", KNOWN_OPENAI_CODEX_KEYS);
    let preserve_openai_responses =
        raw_group_has_unknown_fields(raw, "openai_responses", KNOWN_OPENAI_RESPONSES_KEYS);
    let preserve_tools = raw_group_has_unknown_fields(raw, "tools", KNOWN_TOOL_KEYS);
    let preserve_subagents = raw_group_has_unknown_fields(raw, "subagents", KNOWN_SUBAGENTS_KEYS);
    let preserve_models = raw_group_has_unknown_fields(raw, "models", KNOWN_MODELS_KEYS);
    let object = raw.as_object_mut().expect("settings raw object");
    for legacy_key in [
        "provider",
        "model",
        "thinking_level",
        "herdr",
        "disabled_skills",
    ] {
        object.remove(legacy_key);
    }
    if settings.selected_model.is_default() {
        object.remove("selected_model");
    } else {
        object.insert("selected_model".to_string(), selected_model);
    }
    if scope == SettingsScope::Global {
        if settings.fast.is_default() && !preserve_fast {
            object.remove("fast");
        } else {
            object.insert("fast".to_string(), fast);
        }
    } else {
        object.remove("fast");
    }
    if settings.openai_codex.is_default() && !preserve_openai_codex {
        object.remove("openai_codex");
    } else {
        object.insert("openai_codex".to_string(), openai_codex);
    }
    if settings.openai_responses.is_default() && !preserve_openai_responses {
        object.remove("openai_responses");
    } else {
        object.insert("openai_responses".to_string(), openai_responses);
    }
    if let Some(no_color) = settings.no_color {
        object.insert("no_color".to_string(), serde_json::to_value(no_color)?);
    } else {
        object.remove("no_color");
    }
    if settings.file_autocomplete_respects_gitignore {
        object.remove("file_autocomplete_respects_gitignore");
    } else {
        object.insert(
            "file_autocomplete_respects_gitignore".to_string(),
            serde_json::to_value(settings.file_autocomplete_respects_gitignore)?,
        );
    }
    object.insert("context".to_string(), context);
    if settings.custom_providers.is_empty() {
        object.remove("custom_providers");
    } else {
        object.insert("custom_providers".to_string(), custom);
    }
    if settings.mcp_servers.is_empty() {
        object.remove("mcp_servers");
    } else {
        object.insert("mcp_servers".to_string(), mcp_servers);
    }
    if settings.lsp.is_default() {
        object.remove("lsp");
    } else {
        object.insert("lsp".to_string(), lsp);
    }
    if settings.session_titles.is_default() {
        object.remove("session_titles");
    } else {
        object.insert("session_titles".to_string(), session_titles);
    }
    if settings.compaction.is_default() {
        object.remove("compaction");
    } else {
        object.insert("compaction".to_string(), compaction);
    }
    if settings.tools.is_default() && !preserve_tools {
        object.remove("tools");
    } else {
        object.insert("tools".to_string(), tools);
    }
    if settings.hooks.is_default() && !preserve_default_hooks {
        object.remove("hooks");
    } else {
        object.insert("hooks".to_string(), hooks);
    }
    if settings.instructions.is_default() {
        object.remove("instructions");
    } else {
        object.insert("instructions".to_string(), instructions);
    }
    if settings.skills.is_default() {
        object.remove("skills");
    } else {
        object.insert("skills".to_string(), skills);
    }
    if settings.subagents.is_default() && !preserve_subagents {
        object.remove("subagents");
    } else {
        object.insert("subagents".to_string(), subagents);
    }
    if settings.models.is_default() && !preserve_models {
        object.remove("models");
    } else {
        object.insert("models".to_string(), models);
    }
    if settings.integrations.is_default() {
        object.remove("integrations");
    } else {
        object.insert("integrations".to_string(), integrations);
    }
    if settings.tui.is_default() {
        object.remove("tui");
    } else {
        object.insert("tui".to_string(), tui);
    }
    if settings.provider_stream.is_default() {
        object.remove("provider_stream");
    } else {
        object.insert("provider_stream".to_string(), provider_stream);
    }
    if settings.ttsr.is_default() {
        object.remove("ttsr");
    } else {
        object.insert("ttsr".to_string(), ttsr);
    }
    if settings.selected_primary_agent.is_some() || object.contains_key("selected_primary_agent") {
        object.insert("selected_primary_agent".to_string(), selected_primary_agent);
    }
    if let Some(cache_ttl) = settings.anthropic_cache_ttl {
        object.insert(
            "anthropic_cache_ttl".to_string(),
            serde_json::to_value(cache_ttl)?,
        );
    } else {
        object.remove("anthropic_cache_ttl");
    }
    if scope == SettingsScope::Global {
        insert_default_schema_ref_if_absent(raw);
    }
    Ok(())
}

pub(super) fn preserve_explicit_empty_disabled_list(
    paths: &McPaths,
    scope: SettingsScope,
    kind: SettingsListKind,
) -> anyhow::Result<()> {
    update_settings_json(paths, scope, |raw| {
        let (group, key) = match kind {
            SettingsListKind::Skills => ("skills", "disabled"),
            SettingsListKind::Tools => ("tools", "disabled"),
            SettingsListKind::Subagents => ("subagents", "disabled"),
            SettingsListKind::Models => ("models", "disabled"),
        };
        let object = raw.as_object_mut().expect("settings raw object");
        let group_value = object
            .entry(group.to_string())
            .or_insert_with(|| serde_json::json!({}));
        if !group_value.is_object() {
            *group_value = serde_json::json!({});
        }
        group_value
            .as_object_mut()
            .expect("settings group object")
            .insert(key.to_string(), serde_json::Value::Array(Vec::new()));
        Ok(())
    })
}

pub(super) const KNOWN_FAST_KEYS: &[&str] = &["enabled"];
pub(super) const KNOWN_OPENAI_CODEX_KEYS: &[&str] = &["text_verbosity", "fast_mode"];
pub(super) const KNOWN_OPENAI_RESPONSES_KEYS: &[&str] = &["text_verbosity"];
pub(super) const KNOWN_TOOL_KEYS: &[&str] = &[
    "read",
    "view_image",
    "hash_edit",
    "write",
    "grep",
    "ffgrep",
    "find",
    "fffind",
    "list_files",
    "repo_map",
    "ast_grep",
    "web_extract",
    "bash",
    "subagents",
    "parallel_subagents",
    "output_compression",
    "disabled",
];
pub(super) const KNOWN_SUBAGENTS_KEYS: &[&str] = &["disabled", "schema_validation_max_retries"];
pub(super) const KNOWN_MODELS_KEYS: &[&str] = &["disabled"];

fn tools_value_preserving_unknowns(
    raw: &serde_json::Value,
    tools: &ToolSettings,
) -> anyhow::Result<serde_json::Value> {
    group_value_preserving_unknowns(raw, "tools", tools)
}

fn group_value_preserving_unknowns<T: Serialize>(
    raw: &serde_json::Value,
    group: &str,
    value: &T,
) -> anyhow::Result<serde_json::Value> {
    group_value_preserving_unknowns_except(raw, group, value, &[])
}

fn group_value_preserving_unknowns_except<T: Serialize>(
    raw: &serde_json::Value,
    group: &str,
    value: &T,
    excluded_keys: &[&str],
) -> anyhow::Result<serde_json::Value> {
    let mut next_value = serde_json::to_value(value)?;
    let Some(original) = raw.get(group).and_then(serde_json::Value::as_object) else {
        return Ok(next_value);
    };
    let Some(next) = next_value.as_object_mut() else {
        return Ok(next_value);
    };
    for (key, value) in original {
        if !excluded_keys.contains(&key.as_str()) {
            next.entry(key.clone()).or_insert_with(|| value.clone());
        }
    }
    Ok(next_value)
}

fn raw_group_has_unknown_fields(raw: &serde_json::Value, group: &str, known_keys: &[&str]) -> bool {
    raw.get(group)
        .and_then(serde_json::Value::as_object)
        .is_some_and(|object| object.keys().any(|key| !known_keys.contains(&key.as_str())))
}

fn hooks_value_preserving_unknowns(
    raw: &serde_json::Value,
    hooks: &HookSettings,
) -> anyhow::Result<serde_json::Value> {
    let mut hooks_value = serde_json::to_value(hooks)?;
    let Some(original) = raw.get("hooks").and_then(serde_json::Value::as_object) else {
        return Ok(hooks_value);
    };
    let Some(next) = hooks_value.as_object_mut() else {
        return Ok(hooks_value);
    };
    for (key, value) in original {
        next.entry(key.clone()).or_insert_with(|| value.clone());
    }
    Ok(hooks_value)
}

fn hooks_has_unknown_fields(raw: &serde_json::Value) -> bool {
    const KNOWN_HOOK_KEYS: &[&str] = &[
        "enabled",
        "show_in_tui",
        "payload",
        "timeout_seconds",
        "stdout_max_bytes",
        "stderr_max_bytes",
        "failure_policy",
        "provider_context_injection",
        "provider_context_max_bytes",
        "injected_content",
        "before_tool",
        "after_tool",
        "after_assistant",
        "after_reasoning",
    ];
    raw.get("hooks")
        .and_then(serde_json::Value::as_object)
        .is_some_and(|hooks| {
            hooks
                .keys()
                .any(|key| !KNOWN_HOOK_KEYS.contains(&key.as_str()))
        })
}
