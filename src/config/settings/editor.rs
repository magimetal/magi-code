use serde_json::Value;

use crate::config::{
    McPaths,
    settings_storage::{
        insert_default_schema_ref_if_absent, merge_local_settings_json,
        merge_local_settings_values, read_settings_json_or_empty, settings_path_for_scope,
        update_settings_json,
    },
};

use super::{
    Settings, SettingsScope,
    json::{remove_path, set_path, value_at_path},
    persistence::{parse_settings_document, read_settings},
    tools::{
        validate_listen_audio_max_audio_bytes, validate_listen_audio_model,
        validate_model_identifier, validate_view_image_identifier,
        validate_view_image_max_image_bytes,
    },
};

/// Optional provider/model selections that clear as one null group, not as two null leaves.
pub(crate) const OPTIONAL_MODEL_GROUPS: [&str; 2] = [
    "capabilities.tools.view_image.vision_model",
    "capabilities.tools.listen_audio.audio_model",
];

/// The optional selection that owns this provider/model leaf.
pub(crate) fn optional_model_group(path: &str) -> Option<&'static str> {
    OPTIONAL_MODEL_GROUPS.into_iter().find(|group| {
        path.strip_prefix(*group)
            .is_some_and(|rest| rest.starts_with('.'))
    })
}

/// Canonical leaf paths accepted by the settings modal. No credential or arbitrary JSON writes.
pub(crate) const EDITABLE_SETTINGS_PATHS: &[&str] = &[
    "beta",
    "agent.model.provider",
    "agent.model.model",
    "agent.model.thinking_level",
    "providers.catalog.enabled",
    "knowledge.skills.disabled",
    "capabilities.tools.disabled",
    "agent.subagents.disabled",
    "agent.compaction.provider",
    "agent.compaction.model",
    "agent.compaction.auto.enabled",
    "agent.compaction.auto.threshold_percent",
    "agent.compaction.auto.threshold_tokens",
    "agent.compaction.auto.max_compactions_per_run",
    "agent.context.enabled",
    "agent.context.max_tokens",
    "agent.context.reserve_tokens",
    "agent.context.keep_recent_tokens",
    "agent.subagents.execution.absolute_paths",
    "agent.subagents.execution.max_depth",
    "agent.summarizer.auto_start",
    "agent.summarizer.model",
    "agent.summarizer.provider",
    "agent.summarizer.reasoning",
    "agent.side.provider",
    "agent.side.model",
    "agent.primary_agents.enabled",
    "automation.integrations.herdr.enabled",
    "capabilities.tools.view_image.absolute_paths",
    "capabilities.tools.view_image.max_image_bytes",
    "capabilities.tools.view_image.vision_model",
    "capabilities.tools.view_image.vision_model.provider",
    "capabilities.tools.view_image.vision_model.model",
    "capabilities.tools.listen_audio.absolute_paths",
    "capabilities.tools.listen_audio.max_audio_bytes",
    "capabilities.tools.listen_audio.audio_model",
    "capabilities.tools.listen_audio.audio_model.provider",
    "capabilities.tools.listen_audio.audio_model.model",
    "capabilities.tools.magi_control.compact",
    "capabilities.tools.code_mode.enabled",
    "capabilities.tools.code_mode.code_mode_only",
    "capabilities.tools.code_mode.nudges_enabled",
    "capabilities.tools.code_mode.disabled",
    "capabilities.tools.code_mode.limits.max_source_bytes",
    "capabilities.tools.code_mode.limits.max_inner_calls",
    "capabilities.tools.code_mode.limits.max_runtime_ms",
    "capabilities.tools.code_mode.limits.max_memory_bytes",
    "capabilities.tools.code_mode.limits.max_inner_result_bytes",
    "capabilities.tools.code_mode.limits.max_total_result_bytes",
    "capabilities.tools.code_mode.limits.max_return_bytes",
    "internal_tooling.jev.enabled",
    "internal_tooling.jev.show_debug_messages",
    "internal_tooling.jev.hide_allowed_code_mode_decisions",
    "internal_tooling.jev.completion_verification.enabled",
    "internal_tooling.jev.completion_verification.enforcement_enabled",
    "internal_tooling.jev.completion_verification.threshold",
    "internal_tooling.jev.completion_verification.max_state_bytes",
    "internal_tooling.jev.completion_verification.max_continuations",
    "internal_tooling.jev.completion_verification.failure_policy",
    "internal_tooling.jev.bash_protection.enabled",
    "internal_tooling.jev.bash_protection.protection_level",
    "internal_tooling.jev.bash_protection.failure_policy",
    "internal_tooling.jev.bash_file_tracking.enabled",
    "internal_tooling.jev.humanize_protection.enabled",
    "internal_tooling.jev.humanize_protection.content_threshold",
    "internal_tooling.jev.humanize_protection.humanized_threshold",
    "internal_tooling.jev.humanize_protection.failure_policy",
    "internal_tooling.jev.prompt_injection_protection.enabled",
    "internal_tooling.jev.prompt_injection_protection.enforcement_enabled",
    "internal_tooling.jev.prompt_injection_protection.protection_level",
    "internal_tooling.jev.prompt_injection_protection.max_assessed_bytes",
    "internal_tooling.jev.prompt_injection_protection.failure_policy",
    "internal_tooling.jev.prompt_injection_protection.tools",
    "internal_tooling.jev.skill_suggestion.enabled",
    "internal_tooling.jev.skill_suggestion.gate_threshold",
    "internal_tooling.jev.skill_suggestion.fit_threshold",
    "internal_tooling.jev.compaction_timing.enabled",
    "internal_tooling.jev.compaction_timing.soft_threshold_percent",
    "internal_tooling.jev.compaction_timing.threshold",
    "interface.tui.changes_enabled",
    "interface.tui.prompt_visibility.claude_subscription",
    "interface.tui.prompt_visibility.codex_subscription",
    "interface.tui.prompt_visibility.model",
    "interface.tui.prompt_visibility.agent",
    "interface.tui.prompt_visibility.session_time",
    "interface.tui.prompt_visibility.tokens_in",
    "interface.tui.prompt_visibility.tokens_out",
    "interface.tui.prompt_visibility.token_cache",
    "interface.tui.prompt_visibility.current_context",
    "interface.tui.prompt_visibility.compact_notification",
    "interface.tui.subagent_card_rows",
    "interface.tui.autocomplete.respects_gitignore",
    "knowledge.skills.additional_paths",
    "providers.streaming.semantic_progress_timeout_seconds",
    "providers.streaming.subagent_semantic_progress_timeout_seconds",
    "sessions.titles.enabled",
    "sessions.titles.model",
    "sessions.titles.provider",
    "sessions.psm.enabled",
    "sessions.psm.event_threshold",
];

/// Validation failed before the storage layer could write the document.
#[derive(Debug, thiserror::Error)]
#[error("{0:#}")]
pub(crate) struct SettingsDraftRejected(anyhow::Error);

#[derive(Debug, Clone)]
pub(crate) struct SettingsEditorSnapshot {
    pub settings: Settings,
    pub inherited: Settings,
    pub explicit: std::collections::BTreeSet<&'static str>,
    pub destination: String,
}

/// Read origin metadata on the settings worker, never during drawing or input.
pub(crate) fn load_settings_editor_snapshot(
    paths: &McPaths,
    scope: SettingsScope,
) -> anyhow::Result<SettingsEditorSnapshot> {
    let settings = load_settings_editor(paths, scope)?;
    let target = settings_path_for_scope(paths, scope);
    let raw = read_settings_json_or_empty(&target)?;
    let inherited = match scope {
        SettingsScope::Global => parse_editor_settings(serde_json::json!({}))?,
        SettingsScope::Project => load_settings_editor(paths, SettingsScope::Global)?,
    };
    let explicit = EDITABLE_SETTINGS_PATHS
        .iter()
        .copied()
        .filter(|path| {
            value_at_path(&raw, &path.split('.').collect::<Vec<_>>()).is_some()
                || optional_model_group(path).is_some_and(|group| {
                    value_at_path(&raw, &group.split('.').collect::<Vec<_>>())
                        .is_some_and(Value::is_null)
                })
        })
        .collect();
    Ok(SettingsEditorSnapshot {
        settings,
        inherited,
        explicit,
        destination: target.display().to_string(),
    })
}

/// Global editing shows global values; project editing shows inherited effective values.
pub(crate) fn load_settings_editor(
    paths: &McPaths,
    scope: SettingsScope,
) -> anyhow::Result<Settings> {
    match scope {
        SettingsScope::Global => {
            parse_editor_settings(read_settings_json_or_empty(&paths.settings_file)?)
        }
        SettingsScope::Project => {
            parse_editor_settings(read_settings_json_or_empty(&paths.settings_file)?)?;
            let settings = read_settings(paths)?;
            validate_editor_settings(&settings)?;
            Ok(settings)
        }
    }
}

/// Apply only changed fields to the latest document under the existing storage locks.
/// Values use canonical settings JSON types; null clears optional selections. Send related
/// changes (such as a new image provider and model) together. Project values are explicitly
/// pinned even when equal to inherited values. Returns the validated effective settings.
/// Each `OPTIONAL_MODEL_GROUPS` path accepts only null to clear the optional selection;
/// configure it through its provider/model leaves to preserve unknown nested fields.
pub(crate) fn save_settings_editor(
    paths: &McPaths,
    scope: SettingsScope,
    changes: &[(&str, Value)],
) -> anyhow::Result<Settings> {
    for (path, value) in changes {
        anyhow::ensure!(
            EDITABLE_SETTINGS_PATHS.contains(path),
            "setting is not editable: {path}"
        );
        if OPTIONAL_MODEL_GROUPS.contains(path) {
            anyhow::ensure!(
                value.is_null(),
                "set provider/model fields together, or use null to clear the selection"
            );
        }
    }
    if changes.is_empty() {
        parse_editor_settings(read_settings_json_or_empty(&paths.settings_file)?)?;
        let settings = read_settings(paths)?;
        validate_editor_settings(&settings)?;
        return Ok(settings);
    }
    update_editor_settings(paths, scope, |raw| {
        for (path, value) in changes {
            set_path(raw, &path.split('.').collect::<Vec<_>>(), value.clone())?;
        }
        Ok(())
    })
}

/// One validated scoped write for all preference edits, including availability and resets.
pub(crate) fn save_settings_editor_draft(
    paths: &McPaths,
    scope: SettingsScope,
    changes: &[(&str, Value)],
    removals: &[&str],
) -> anyhow::Result<Settings> {
    for path in changes
        .iter()
        .map(|(path, _)| *path)
        .chain(removals.iter().copied())
    {
        anyhow::ensure!(
            EDITABLE_SETTINGS_PATHS.contains(&path),
            "setting is not editable: {path}"
        );
    }
    for (path, value) in changes {
        if OPTIONAL_MODEL_GROUPS.contains(path) {
            anyhow::ensure!(
                value.is_null(),
                "set provider/model fields together, or use null to clear the selection"
            );
        }
    }
    update_editor_settings(paths, scope, |raw| {
        for path in removals {
            remove_path(raw, &path.split('.').collect::<Vec<_>>());
        }
        for (path, value) in changes {
            set_path(raw, &path.split('.').collect::<Vec<_>>(), value.clone())?;
        }
        Ok(())
    })
}

pub(crate) fn set_code_mode_tool_enabled(
    paths: &McPaths,
    scope: SettingsScope,
    name: &str,
    enabled: bool,
) -> anyhow::Result<Settings> {
    let canonical = crate::tools::names::canonical_disabled_key(name)?;
    update_editor_settings(paths, scope, |raw| {
        let effective = match scope {
            SettingsScope::Global => raw.clone(),
            SettingsScope::Project => merge_local_settings_values(
                read_settings_json_or_empty(&paths.settings_file)?,
                raw.clone(),
            )?,
        };
        let mut disabled = parse_editor_settings(effective)?.tools.code_mode.disabled;
        disabled.retain(|entry| {
            crate::tools::names::canonical_disabled_key(entry).is_ok_and(|entry| entry != canonical)
        });
        if !enabled {
            disabled.push(canonical);
        }
        set_path(
            raw,
            &["capabilities", "tools", "code_mode", "disabled"],
            serde_json::json!(disabled),
        )
    })
}

fn update_editor_settings(
    paths: &McPaths,
    scope: SettingsScope,
    mutate: impl FnOnce(&mut Value) -> anyhow::Result<()>,
) -> anyhow::Result<Settings> {
    let mut saved = None;
    update_settings_json(paths, scope, |raw| {
        let validate = || -> anyhow::Result<Settings> {
            mutate(raw)?;
            // Validate Global independently of Project overrides.
            if scope == SettingsScope::Global {
                parse_editor_settings(raw.clone())?;
            }
            let effective = match scope {
                SettingsScope::Global => {
                    insert_default_schema_ref_if_absent(raw);
                    merge_local_settings_json(paths, raw.clone())?
                }
                SettingsScope::Project => {
                    let global = read_settings_json_or_empty(&paths.settings_file)?;
                    parse_editor_settings(global.clone())?;
                    merge_local_settings_values(global, raw.clone())?
                }
            };
            let settings = parse_editor_settings(effective)?;
            settings
                .session_titles
                .eligible_config()
                .map_err(anyhow::Error::msg)?;
            Ok(settings)
        };
        saved = Some(validate().map_err(SettingsDraftRejected)?);
        Ok(())
    })?;
    saved.ok_or_else(|| anyhow::anyhow!("settings update produced no result"))
}

fn parse_editor_settings(raw: Value) -> anyhow::Result<Settings> {
    let document = parse_settings_document(raw)?;
    validate_editor_settings(&document.settings)?;
    Ok(document.settings)
}

fn validate_editor_settings(settings: &Settings) -> anyhow::Result<()> {
    settings.tools.code_mode.validate()?;
    if settings.compaction.provider.is_some() || settings.compaction.model.is_some() {
        // Validate overrides with the runtime contract; inherited active selection is not edited here.
        settings
            .compaction
            .resolve_config("", "")
            .map_err(anyhow::Error::msg)?;
    }
    let image = &settings.tools.view_image;
    validate_view_image_max_image_bytes(image.max_image_bytes)?;
    if let Some(model) = &image.vision_model {
        validate_view_image_identifier("provider", &model.provider)?;
        validate_view_image_identifier("model", &model.model)?;
    }
    let audio = &settings.tools.listen_audio;
    validate_listen_audio_max_audio_bytes(audio.max_audio_bytes)?;
    if let Some(selection) = &audio.audio_model {
        validate_listen_audio_model(selection)?;
    }
    anyhow::ensure!(
        settings.tools.subagents.max_depth
            == super::tools::clamp_subagent_max_depth(settings.tools.subagents.max_depth),
        "agent.subagents.execution.max_depth must be between 1 and {}",
        crate::subagents::MAX_SUBAGENT_MAX_DEPTH
    );
    for (field, value) in [
        ("agent.model.provider", &settings.selected_model.provider),
        ("agent.model.model", &settings.selected_model.model),
        (
            "sessions.titles.provider",
            &settings.session_titles.provider,
        ),
        ("sessions.titles.model", &settings.session_titles.model),
    ] {
        if let Some(value) = value {
            validate_model_identifier(field, value)?;
        }
    }
    Ok(())
}
