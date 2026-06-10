use crate::{persistence::atomic_write, thinking::ThinkingLevel};
use serde::{Deserialize, Serialize, de};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

use super::{
    CustomProviderConfig, HookSettings, McPaths,
    custom_provider_config::validate_custom_provider_id,
};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Settings {
    pub provider: Option<String>,
    pub model: Option<String>,
    pub no_color: Option<bool>,
    #[serde(
        default = "default_file_autocomplete_respects_gitignore",
        skip_serializing_if = "is_true"
    )]
    pub file_autocomplete_respects_gitignore: bool,
    pub context: Option<crate::context::ContextBudget>,
    #[serde(default, skip_serializing_if = "SessionTitleSettings::is_default")]
    pub session_titles: SessionTitleSettings,
    #[serde(default, skip_serializing_if = "CompactionSettings::is_default")]
    pub compaction: CompactionSettings,
    #[serde(
        default,
        skip_serializing_if = "crate::tools::ToolSettings::is_default"
    )]
    pub tools: crate::tools::ToolSettings,
    #[serde(default, skip_serializing_if = "HookSettings::is_default")]
    pub hooks: HookSettings,
    #[serde(default, skip_serializing_if = "SkillsSettings::is_default")]
    pub skills: SkillsSettings,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub custom_providers: BTreeMap<String, CustomProviderConfig>,
    #[serde(default, skip_serializing_if = "HerdrSettings::is_default")]
    pub herdr: HerdrSettings,
    #[serde(default, skip_serializing_if = "TuiSettings::is_default")]
    pub tui: TuiSettings,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thinking_level: Option<ThinkingLevel>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected_primary_agent: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub disabled_skills: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            provider: None,
            model: None,
            no_color: None,
            file_autocomplete_respects_gitignore: true,
            context: None,
            session_titles: SessionTitleSettings::default(),
            compaction: CompactionSettings::default(),
            tools: crate::tools::ToolSettings::default(),
            hooks: HookSettings::default(),
            skills: SkillsSettings::default(),
            custom_providers: BTreeMap::new(),
            herdr: HerdrSettings::default(),
            tui: TuiSettings::default(),
            thinking_level: None,
            selected_primary_agent: None,
            disabled_skills: Vec::new(),
        }
    }
}

fn default_file_autocomplete_respects_gitignore() -> bool {
    true
}

fn is_true(value: &bool) -> bool {
    *value
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct HerdrSettings {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default, flatten)]
    extra: BTreeMap<String, serde_json::Value>,
}

impl HerdrSettings {
    pub fn is_default(&self) -> bool {
        self == &Self::default()
    }
}

#[derive(Debug, Clone, Copy, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TuiEffectMode {
    Off,
    Reduced,
    #[default]
    Standard,
    Full,
}

impl<'de> Deserialize<'de> for TuiEffectMode {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        match value.as_str() {
            "off" => Ok(Self::Off),
            "reduced" => Ok(Self::Reduced),
            "standard" => Ok(Self::Standard),
            "full" => Ok(Self::Full),
            _ => Err(de::Error::unknown_variant(
                &value,
                &["off", "reduced", "standard", "full"],
            )),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TuiSettings {
    #[serde(default, skip_serializing_if = "is_standard_tui_effect_mode")]
    pub effects: TuiEffectMode,
    #[serde(default, flatten)]
    extra: BTreeMap<String, serde_json::Value>,
}

impl Default for TuiSettings {
    fn default() -> Self {
        Self {
            effects: TuiEffectMode::Standard,
            extra: BTreeMap::new(),
        }
    }
}

impl TuiSettings {
    pub fn is_default(&self) -> bool {
        self == &Self::default()
    }
}

fn is_standard_tui_effect_mode(value: &TuiEffectMode) -> bool {
    *value == TuiEffectMode::Standard
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct SkillsSettings {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub additional_paths: Vec<PathBuf>,
    #[serde(default, flatten)]
    extra: BTreeMap<String, serde_json::Value>,
}

impl SkillsSettings {
    pub fn is_default(&self) -> bool {
        self == &Self::default()
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct CompactionSettings {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CompactionConfig {
    pub(crate) provider: String,
    pub(crate) model: String,
}

impl CompactionSettings {
    pub fn is_default(&self) -> bool {
        self == &Self::default()
    }

    pub(crate) fn resolve_config(
        &self,
        active_provider: &str,
        active_model: &str,
    ) -> Result<CompactionConfig, String> {
        let provider = self.provider.as_deref().map(str::trim);
        let model = self.model.as_deref().map(str::trim);
        match (provider, model) {
            (None, None) => Ok(CompactionConfig {
                provider: non_blank_active(active_provider, "provider")?.to_string(),
                model: non_blank_active(active_model, "model")?.to_string(),
            }),
            (Some(provider), Some(model)) if !provider.is_empty() && !model.is_empty() => {
                Ok(CompactionConfig {
                    provider: provider.to_string(),
                    model: model.to_string(),
                })
            }
            _ => Err("compaction.provider and compaction.model must either both be configured and non-blank, or both be omitted to inherit the active provider/model".to_string()),
        }
    }
}

fn non_blank_active<'a>(value: &'a str, field: &str) -> Result<&'a str, String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        Err(format!(
            "active assistant {field} is blank; set active provider/model or configure both compaction.provider and compaction.model"
        ))
    } else {
        Ok(trimmed)
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct SessionTitleSettings {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SessionTitleConfig {
    pub(crate) provider: String,
    pub(crate) model: String,
}

impl SessionTitleSettings {
    pub fn is_default(&self) -> bool {
        self == &Self::default()
    }

    pub(crate) fn eligible_config(&self) -> Result<Option<SessionTitleConfig>, String> {
        if !self.enabled {
            return Ok(None);
        }
        let provider = self
            .provider
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| "session_titles.enabled is true but session_titles.provider is missing or blank; set an explicit title provider or disable session_titles".to_string())?;
        let model = self
            .model
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| "session_titles.enabled is true but session_titles.model is missing or blank; set an explicit title model or disable session_titles".to_string())?;
        Ok(Some(SessionTitleConfig {
            provider: provider.to_string(),
            model: model.to_string(),
        }))
    }
}

pub fn upsert_custom_provider(
    paths: &McPaths,
    id: &str,
    config: CustomProviderConfig,
) -> anyhow::Result<()> {
    let id = validate_custom_provider_id(id)?;
    update_settings_preserving_unknown_top_level_fields(paths, |settings| {
        settings.custom_providers.insert(id, config);
    })
}

pub fn remove_custom_provider(paths: &McPaths, id: &str) -> anyhow::Result<bool> {
    let id = validate_custom_provider_id(id)?;
    let mut removed = false;
    update_settings_preserving_unknown_top_level_fields(paths, |settings| {
        removed = settings.custom_providers.remove(&id).is_some();
    })?;
    Ok(removed)
}

pub(crate) fn disabled_skill_names_from_settings(settings: &Settings) -> BTreeSet<String> {
    settings
        .disabled_skills
        .iter()
        .map(|name| name.trim())
        .filter(|name| !name.is_empty())
        .map(ToString::to_string)
        .collect()
}

pub fn disabled_skill_names(paths: &McPaths) -> anyhow::Result<BTreeSet<String>> {
    Ok(disabled_skill_names_from_settings(&read_settings(paths)?))
}

pub fn selected_primary_agent(paths: &McPaths) -> anyhow::Result<Option<String>> {
    Ok(read_settings(paths)?.selected_primary_agent)
}

pub(crate) fn load_config_with_settings(
    paths: McPaths,
    cli: super::CliConfigOverrides,
) -> anyhow::Result<(super::EffectiveConfig, Settings)> {
    let settings = read_settings(&paths)?;
    let config = super::EffectiveConfig::from_loaded_settings(paths, cli, settings.clone())?;
    Ok((config, settings))
}

pub fn set_thinking_level(paths: &McPaths, level: ThinkingLevel) -> anyhow::Result<ThinkingLevel> {
    update_settings_preserving_unknown_top_level_fields(paths, |settings| {
        settings.thinking_level = Some(level);
    })?;
    Ok(level)
}

pub fn set_selected_primary_agent(
    paths: &McPaths,
    selected: Option<&str>,
) -> anyhow::Result<Option<String>> {
    let selected = selected
        .map(crate::primary_agents::validate_primary_agent_id)
        .transpose()?;
    update_settings_preserving_unknown_top_level_fields(paths, |settings| {
        settings.selected_primary_agent = selected.clone();
    })?;
    Ok(selected)
}

pub fn set_skill_disabled(
    paths: &McPaths,
    skill_name: &str,
    disabled: bool,
) -> anyhow::Result<BTreeSet<String>> {
    let skill_name = skill_name.trim();
    if skill_name.is_empty() {
        anyhow::bail!("skill name must be non-empty");
    }
    let mut effective = BTreeSet::new();
    update_settings_preserving_unknown_top_level_fields(paths, |settings| {
        effective = disabled_skill_names_from_settings(settings);
        if disabled {
            effective.insert(skill_name.to_string());
        } else {
            effective.remove(skill_name);
        }
        settings.disabled_skills = effective.iter().cloned().collect();
    })?;
    Ok(effective)
}

pub(crate) fn set_selected_model(
    paths: &McPaths,
    provider: &str,
    model: &str,
) -> anyhow::Result<()> {
    fs::create_dir_all(&paths.root)?;
    let original = fs::read_to_string(&paths.settings_file).unwrap_or_else(|_| "{}".to_string());
    let mut raw: serde_json::Value = serde_json::from_str(&original)?;
    serde_json::from_value::<Settings>(raw.clone())?;
    let object = raw
        .as_object_mut()
        .ok_or_else(|| anyhow::anyhow!("settings.json must contain a JSON object"))?;
    object.insert("provider".to_string(), serde_json::json!(provider));
    object.insert("model".to_string(), serde_json::json!(model));
    atomic_write(
        &paths.settings_file,
        serde_json::to_string_pretty(&raw)?.as_bytes(),
    )?;
    Ok(())
}

pub fn update_settings_preserving_unknown_top_level_fields(
    paths: &McPaths,
    mutate: impl FnOnce(&mut Settings),
) -> anyhow::Result<()> {
    fs::create_dir_all(&paths.root)?;
    let original = fs::read_to_string(&paths.settings_file).unwrap_or_else(|_| "{}".to_string());
    let mut raw: serde_json::Value = serde_json::from_str(&original)?;
    if !raw.is_object() {
        raw = serde_json::json!({});
    }
    let mut settings: Settings = serde_json::from_value(raw.clone())?;
    mutate(&mut settings);
    let custom = serde_json::to_value(&settings.custom_providers)?;
    let session_titles = serde_json::to_value(&settings.session_titles)?;
    let compaction = serde_json::to_value(&settings.compaction)?;
    let hooks = serde_json::to_value(&settings.hooks)?;
    let skills = serde_json::to_value(&settings.skills)?;
    let herdr = serde_json::to_value(&settings.herdr)?;
    let tui = serde_json::to_value(&settings.tui)?;
    let thinking_level = serde_json::to_value(settings.thinking_level)?;
    let selected_primary_agent = serde_json::to_value(&settings.selected_primary_agent)?;
    let disabled_skills = serde_json::to_value(&settings.disabled_skills)?;
    let object = raw.as_object_mut().expect("settings raw object");
    if settings.custom_providers.is_empty() {
        object.remove("custom_providers");
    } else {
        object.insert("custom_providers".to_string(), custom);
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
    if settings.hooks.is_default() {
        object.remove("hooks");
    } else {
        object.insert("hooks".to_string(), hooks);
    }
    if settings.skills.is_default() {
        object.remove("skills");
    } else {
        object.insert("skills".to_string(), skills);
    }
    if settings.herdr.is_default() {
        object.remove("herdr");
    } else {
        object.insert("herdr".to_string(), herdr);
    }
    if settings.tui.is_default() {
        object.remove("tui");
    } else {
        object.insert("tui".to_string(), tui);
    }
    if settings.thinking_level.is_some() {
        object.insert("thinking_level".to_string(), thinking_level);
    } else {
        object.remove("thinking_level");
    }
    if settings.selected_primary_agent.is_some() || object.contains_key("selected_primary_agent") {
        object.insert("selected_primary_agent".to_string(), selected_primary_agent);
    }
    if settings.disabled_skills.is_empty() {
        object.remove("disabled_skills");
    } else {
        object.insert("disabled_skills".to_string(), disabled_skills);
    }
    atomic_write(
        &paths.settings_file,
        serde_json::to_string_pretty(&raw)?.as_bytes(),
    )?;
    Ok(())
}

pub fn read_settings(paths: &McPaths) -> anyhow::Result<Settings> {
    read_json_if_exists(&paths.settings_file).map(|settings| settings.unwrap_or_default())
}

pub fn write_settings(paths: &McPaths, settings: &Settings) -> anyhow::Result<()> {
    fs::create_dir_all(&paths.root)?;
    atomic_write(
        &paths.settings_file,
        serde_json::to_string_pretty(settings)?.as_bytes(),
    )?;
    Ok(())
}

fn read_json_if_exists<T: for<'de> Deserialize<'de>>(path: &Path) -> anyhow::Result<Option<T>> {
    if !path.exists() {
        return Ok(None);
    }
    let text = fs::read_to_string(path)?;
    Ok(Some(serde_json::from_str(&text)?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn skills_settings_deserialize_additional_paths() {
        let settings: Settings = serde_json::from_str(
            r#"{"skills":{"additional_paths":["/opt/magi-skills","/Users/test/skills"]}}"#,
        )
        .unwrap();

        assert_eq!(
            settings.skills.additional_paths,
            vec![
                PathBuf::from("/opt/magi-skills"),
                PathBuf::from("/Users/test/skills")
            ]
        );
    }

    #[test]
    fn herdr_settings_default_enabled_and_unknown_fields() {
        let absent: Settings = serde_json::from_str("{}").unwrap();
        assert!(absent.herdr.is_default());
        assert!(!absent.herdr.enabled);

        let enabled: Settings =
            serde_json::from_str(r#"{"herdr":{"enabled":true,"future":"kept"}}"#).unwrap();
        assert!(enabled.herdr.enabled);
        let value = serde_json::to_value(&enabled).unwrap();
        assert_eq!(value["herdr"]["enabled"], true);
        assert_eq!(value["herdr"]["future"], "kept");

        let default_value = serde_json::to_value(Settings::default()).unwrap();
        assert!(default_value.get("herdr").is_none());
    }
}
