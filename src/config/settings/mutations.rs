use std::collections::BTreeSet;

use crate::{
    config::{
        CustomProviderConfig, McPaths,
        settings_storage::{
            insert_default_schema_ref_if_absent, read_settings_json_or_empty,
            settings_path_for_scope, update_settings_json,
        },
        validate_custom_provider_id,
    },
    primary_agents::validate_primary_agent_id,
};

use super::{
    core::{AppearanceSettings, Settings, SettingsListKind, SettingsScope},
    json::{has_path, set_path},
    persistence::{
        read_settings, read_settings_for_scope,
        update_settings_for_scope_preserving_unknown_top_level_fields,
        update_settings_for_scope_with_list, update_settings_preserving_unknown_top_level_fields,
    },
    validation::{validate_mcp_server_name, validate_settings},
    wire::validate_settings_schema_version,
};

fn validate_global_appearance(raw: &serde_json::Value) -> anyhow::Result<()> {
    let Some(interface) = raw.get("interface") else {
        return Ok(());
    };
    let interface = interface
        .as_object()
        .ok_or_else(|| anyhow::anyhow!("settings interface must be a JSON object"))?;
    let Some(appearance) = interface.get("appearance") else {
        return Ok(());
    };
    serde_json::from_value::<AppearanceSettings>(appearance.clone())
        .map(|_| ())
        .map_err(|error| anyhow::anyhow!("invalid settings interface.appearance: {error}"))
}

pub(crate) fn upsert_custom_provider(
    paths: &McPaths,
    id: &str,
    mut config: CustomProviderConfig,
) -> anyhow::Result<()> {
    let id = validate_custom_provider_id(id)?;
    update_settings_preserving_unknown_top_level_fields(paths, |settings| {
        if let Some(existing) = settings.custom_providers.get(&id) {
            config.use_responses_endpoint = existing.use_responses_endpoint;
            config.reasoning_protocol = existing.reasoning_protocol;
            config.extra_models = existing.extra_models.clone();
        }
        settings.custom_providers.insert(id, config);
    })
}

pub(crate) fn remove_custom_provider(paths: &McPaths, id: &str) -> anyhow::Result<bool> {
    let id = validate_custom_provider_id(id)?;
    let mut removed = false;
    update_settings_preserving_unknown_top_level_fields(paths, |settings| {
        removed = settings.custom_providers.remove(&id).is_some();
    })?;
    Ok(removed)
}

pub(crate) fn disabled_skill_names_from_settings(settings: &Settings) -> BTreeSet<String> {
    normalized_name_set(&settings.skills.disabled)
}

pub(crate) fn disabled_tool_names_from_settings(settings: &Settings) -> BTreeSet<String> {
    // Saved lists can outlive tools. Only canonical keys belong in delegated task scopes.
    settings
        .tools
        .disabled
        .iter()
        .filter_map(|name| crate::tools::names::canonical_disabled_key(name.trim()).ok())
        .collect()
}

pub(crate) fn disabled_subagent_profile_names_from_settings(
    settings: &Settings,
) -> BTreeSet<String> {
    normalized_name_set(&settings.subagents.disabled)
}

pub(crate) fn enabled_model_ids_from_settings(settings: &Settings) -> BTreeSet<String> {
    normalized_name_set(&settings.models.enabled)
}

fn normalized_name_set(names: &[String]) -> BTreeSet<String> {
    names
        .iter()
        .map(|name| name.trim())
        .filter(|name| !name.is_empty())
        .map(ToString::to_string)
        .collect()
}

fn list_names_from_settings(settings: &Settings, kind: SettingsListKind) -> BTreeSet<String> {
    match kind {
        SettingsListKind::Skills => disabled_skill_names_from_settings(settings),
        SettingsListKind::Tools => normalized_name_set(&settings.tools.disabled),
        SettingsListKind::Subagents => disabled_subagent_profile_names_from_settings(settings),
        SettingsListKind::Models => enabled_model_ids_from_settings(settings),
    }
}

pub(crate) fn fast_mode_enabled(paths: &McPaths, ultrafast: bool) -> anyhow::Result<bool> {
    let fast = read_settings_for_scope(paths, SettingsScope::Global)?.fast;
    Ok(fast.enabled && fast.ultrafast == ultrafast)
}

pub(crate) fn set_panel_layout(
    paths: &McPaths,
    layout: &super::agent::PanelLayoutSettings,
) -> anyhow::Result<()> {
    update_settings_json(paths, SettingsScope::Global, |raw| {
        validate_settings_schema_version(raw)?;
        // Patch only owned leaves under the storage lock; retain newer settings
        // and unknown fields, including those inside panel_layout.
        for (field, value) in [
            ("open", serde_json::to_value(&layout.open)?),
            ("pinned", serde_json::Value::Bool(layout.pinned)),
            (
                "opened_by_pin",
                serde_json::Value::Bool(layout.opened_by_pin),
            ),
        ] {
            set_path(raw, &["interface", "tui", "panel_layout", field], value)?;
        }
        let settings: Settings = serde_json::from_value(raw.clone())?;
        validate_settings(&settings)?;
        insert_default_schema_ref_if_absent(raw);
        Ok(())
    })?;
    Ok(())
}

pub(crate) fn set_fast_mode(
    paths: &McPaths,
    enabled: bool,
    ultrafast: bool,
) -> anyhow::Result<bool> {
    update_settings_for_scope_preserving_unknown_top_level_fields(
        paths,
        SettingsScope::Global,
        |settings| {
            settings.fast.enabled = enabled;
            settings.fast.ultrafast = enabled && ultrafast;
        },
    )?;
    Ok(enabled)
}

pub(crate) fn toggle_fast_mode(paths: &McPaths, ultrafast: bool) -> anyhow::Result<bool> {
    let mut enabled = false;
    update_settings_for_scope_preserving_unknown_top_level_fields(
        paths,
        SettingsScope::Global,
        |settings| {
            enabled = !(settings.fast.enabled && settings.fast.ultrafast == ultrafast);
            settings.fast.enabled = enabled;
            settings.fast.ultrafast = enabled && ultrafast;
        },
    )?;
    Ok(enabled)
}

pub(crate) fn set_selected_primary_agent(
    paths: &McPaths,
    selected: Option<&str>,
) -> anyhow::Result<Option<String>> {
    let selected = selected.map(validate_primary_agent_id).transpose()?;
    update_settings_preserving_unknown_top_level_fields(paths, |settings| {
        settings.selected_primary_agent = selected.clone();
    })?;
    Ok(selected)
}

pub(crate) fn set_skill_disabled_for_scope(
    paths: &McPaths,
    scope: SettingsScope,
    skill_name: &str,
    disabled: bool,
) -> anyhow::Result<BTreeSet<String>> {
    update_list_name_for_scope(paths, scope, SettingsListKind::Skills, skill_name, disabled)
}

pub(crate) fn set_tool_disabled(
    paths: &McPaths,
    scope: SettingsScope,
    tool_name: &str,
    disabled: bool,
) -> anyhow::Result<BTreeSet<String>> {
    update_list_name_for_scope(paths, scope, SettingsListKind::Tools, tool_name, disabled)
}

pub(crate) fn set_subagent_profile_disabled(
    paths: &McPaths,
    scope: SettingsScope,
    profile_id: &str,
    disabled: bool,
) -> anyhow::Result<BTreeSet<String>> {
    update_list_name_for_scope(
        paths,
        scope,
        SettingsListKind::Subagents,
        profile_id,
        disabled,
    )
}

pub(crate) fn set_model_enabled_for_scope(
    paths: &McPaths,
    scope: SettingsScope,
    model_id: &str,
    enabled: bool,
) -> anyhow::Result<BTreeSet<String>> {
    update_list_name_for_scope(paths, scope, SettingsListKind::Models, model_id, enabled)
}

fn update_list_name_for_scope(
    paths: &McPaths,
    scope: SettingsScope,
    kind: SettingsListKind,
    name: &str,
    included: bool,
) -> anyhow::Result<BTreeSet<String>> {
    let name = name.trim();
    if name.is_empty() {
        anyhow::bail!("setting name must be non-empty");
    }
    let mut effective = BTreeSet::new();
    update_settings_for_scope_with_list(paths, scope, Some(kind), |settings| {
        effective = list_names_from_settings(settings, kind);
        if included {
            effective.insert(name.to_string());
        } else {
            effective.remove(name);
        }
        let list = effective.iter().cloned().collect();
        match kind {
            SettingsListKind::Skills => settings.skills.disabled = list,
            SettingsListKind::Tools => settings.tools.disabled = list,
            SettingsListKind::Subagents => settings.subagents.disabled = list,
            SettingsListKind::Models => settings.models.enabled = list,
        }
    })?;
    Ok(effective)
}

pub(crate) fn list_names_for_modal_scope(
    paths: &McPaths,
    scope: SettingsScope,
    kind: SettingsListKind,
) -> anyhow::Result<BTreeSet<String>> {
    if scope == SettingsScope::Project && !scope_has_list(paths, scope, kind)? {
        return Ok(list_names_from_settings(&read_settings(paths)?, kind));
    }
    let settings = if scope == SettingsScope::Project {
        // Read the effective project settings so a partial local override is
        // not required to be valid without its global base.
        read_settings(paths)?
    } else {
        read_settings_for_scope(paths, scope)?
    };
    Ok(list_names_from_settings(&settings, kind))
}

pub(crate) fn scope_has_list(
    paths: &McPaths,
    scope: SettingsScope,
    kind: SettingsListKind,
) -> anyhow::Result<bool> {
    let raw = read_settings_json_or_empty(&settings_path_for_scope(paths, scope))?;
    validate_settings_schema_version(&raw)?;
    Ok(match kind {
        SettingsListKind::Skills => has_path(raw.as_object(), &["knowledge", "skills", "disabled"]),
        SettingsListKind::Tools => {
            has_path(raw.as_object(), &["capabilities", "tools", "disabled"])
        }
        SettingsListKind::Subagents => {
            has_path(raw.as_object(), &["agent", "subagents", "disabled"])
        }
        SettingsListKind::Models => has_path(raw.as_object(), &["providers", "catalog", "enabled"]),
    })
}

pub(crate) fn set_mcp_server_enabled(
    paths: &McPaths,
    name: &str,
    enabled: bool,
    expected: &super::mcp::McpApprovalIdentity,
) -> anyhow::Result<()> {
    validate_mcp_server_name(name)?;
    super::mcp::set_server_approval(paths, name, enabled, expected)
}

pub(crate) fn set_selected_model(
    paths: &McPaths,
    provider: &str,
    model: &str,
) -> anyhow::Result<()> {
    update_settings_preserving_unknown_top_level_fields(paths, |settings| {
        settings.selected_model.provider = Some(provider.to_string());
        settings.selected_model.model = Some(model.to_string());
    })
}

pub(crate) fn set_appearance_theme(paths: &McPaths, theme_id: &str) -> anyhow::Result<()> {
    if theme_id.is_empty() {
        anyhow::bail!("theme ID must not be empty");
    }
    update_settings_json(paths, SettingsScope::Global, |raw| {
        validate_global_appearance(raw)?;
        set_path(
            raw,
            &["interface", "appearance", "theme"],
            serde_json::Value::String(theme_id.to_string()),
        )?;
        validate_global_appearance(raw)?;
        insert_default_schema_ref_if_absent(raw);
        let settings: Settings = serde_json::from_value(raw.clone())?;
        validate_settings(&settings)?;
        Ok(())
    })?;
    Ok(())
}
