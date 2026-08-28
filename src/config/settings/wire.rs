use schemars::JsonSchema;
use serde::{Deserialize, de};
use serde_json::Value;

use super::{
    agent::{
        CompactionSettings, HerdrSettings, InstructionsSettings, IntegrationsSettings,
        ModelsSettings, SessionTitleSettings, SkillsSettings, SubagentsSettings, TuiSettings,
    },
    core::{
        AnthropicCacheTtl, AppearanceSettings, FastSettings, OpenAiCodexSettings,
        OpenAiResponsesSettings, SessionSettings, Settings,
    },
    helpers::{default_file_autocomplete_respects_gitignore, has_path, is_true},
    providers::{ProviderStreamSettings, SelectedModelSettings, TtsrSettings},
    services::{LspSettings, McpServersSettings},
    tools::ToolSettings,
};
use crate::config::{CustomProviderConfig, HookSettings};
use crate::thinking::ThinkingLevel;

// Keep settings-file-only additions independent from the public, struct-literal-constructible
// `Settings` API. Appearance is represented by the crate-private settings document sidecar.
#[expect(
    dead_code,
    reason = "Fields describe the settings-file schema consumed by schemars."
)]
#[derive(JsonSchema)]
struct SettingsSchema {
    #[serde(default, skip_serializing_if = "FastSettings::is_default")]
    pub fast: FastSettings,
    #[serde(default, skip_serializing_if = "SelectedModelSettings::is_default")]
    pub selected_model: SelectedModelSettings,
    #[serde(default, skip_serializing_if = "OpenAiCodexSettings::is_default")]
    pub openai_codex: OpenAiCodexSettings,
    #[serde(default, skip_serializing_if = "OpenAiResponsesSettings::is_default")]
    pub openai_responses: OpenAiResponsesSettings,
    #[serde(default, skip_serializing_if = "AppearanceSettings::is_default")]
    pub appearance: AppearanceSettings,
    pub no_color: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anthropic_cache_ttl: Option<AnthropicCacheTtl>,
    #[serde(
        default = "default_file_autocomplete_respects_gitignore",
        skip_serializing_if = "is_true"
    )]
    pub file_autocomplete_respects_gitignore: bool,
    pub context: Option<crate::context::ContextBudget>,
    #[serde(default, skip_serializing_if = "SessionTitleSettings::is_default")]
    pub session_titles: SessionTitleSettings,
    #[serde(default, skip_serializing_if = "SessionSettings::is_default")]
    pub sessions: SessionSettings,
    #[serde(default, skip_serializing_if = "CompactionSettings::is_default")]
    pub compaction: CompactionSettings,
    #[serde(default, skip_serializing_if = "ToolSettings::is_default")]
    pub tools: ToolSettings,
    #[serde(default, skip_serializing_if = "SubagentsSettings::is_default")]
    pub subagents: SubagentsSettings,
    #[serde(default, skip_serializing_if = "ModelsSettings::is_default")]
    pub models: ModelsSettings,
    #[serde(default, skip_serializing_if = "HookSettings::is_default")]
    pub hooks: HookSettings,
    #[serde(default, skip_serializing_if = "InstructionsSettings::is_default")]
    pub instructions: InstructionsSettings,
    #[serde(default, skip_serializing_if = "SkillsSettings::is_default")]
    pub skills: SkillsSettings,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub custom_providers: std::collections::BTreeMap<String, CustomProviderConfig>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub mcp_servers: McpServersSettings,
    #[serde(default, skip_serializing_if = "LspSettings::is_default")]
    pub lsp: LspSettings,
    #[serde(default, skip_serializing_if = "IntegrationsSettings::is_default")]
    pub integrations: IntegrationsSettings,
    #[serde(default, skip_serializing_if = "TuiSettings::is_default")]
    pub tui: TuiSettings,
    #[serde(default, skip_serializing_if = "ProviderStreamSettings::is_default")]
    pub provider_stream: ProviderStreamSettings,
    #[serde(default, skip_serializing_if = "TtsrSettings::is_default")]
    pub ttsr: TtsrSettings,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected_primary_agent: Option<String>,
}

impl JsonSchema for Settings {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "Settings".into()
    }

    fn json_schema(generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
        SettingsSchema::json_schema(generator)
    }
}

#[derive(Debug, Default, Deserialize)]
struct SettingsWire {
    #[serde(default)]
    fast: FastSettings,
    #[serde(default)]
    selected_model: SelectedModelSettings,
    #[serde(default)]
    openai_codex: OpenAiCodexSettings,
    #[serde(default)]
    openai_responses: OpenAiResponsesSettings,
    #[serde(default)]
    provider: Option<String>,
    #[serde(default)]
    model: Option<String>,
    #[serde(default)]
    no_color: Option<bool>,
    #[serde(default)]
    appearance: AppearanceSettings,
    #[serde(default)]
    anthropic_cache_ttl: Option<AnthropicCacheTtl>,
    #[serde(default = "default_file_autocomplete_respects_gitignore")]
    file_autocomplete_respects_gitignore: bool,
    #[serde(default)]
    context: Option<crate::context::ContextBudget>,
    #[serde(default)]
    session_titles: SessionTitleSettings,
    #[serde(default)]
    compaction: CompactionSettings,
    #[serde(default)]
    tools: ToolSettings,
    #[serde(default)]
    subagents: SubagentsSettings,
    #[serde(default)]
    models: ModelsSettings,
    #[serde(default)]
    hooks: HookSettings,
    #[serde(default)]
    instructions: InstructionsSettings,
    #[serde(default)]
    skills: SkillsSettings,
    #[serde(default)]
    custom_providers: std::collections::BTreeMap<String, CustomProviderConfig>,
    #[serde(default)]
    mcp_servers: McpServersSettings,
    #[serde(default)]
    lsp: LspSettings,
    #[serde(default)]
    integrations: IntegrationsSettings,
    #[serde(default)]
    herdr: HerdrSettings,
    #[serde(default)]
    tui: TuiSettings,
    #[serde(default)]
    provider_stream: ProviderStreamSettings,
    #[serde(default)]
    ttsr: TtsrSettings,
    #[serde(default)]
    thinking_level: Option<ThinkingLevel>,
    #[serde(default)]
    selected_primary_agent: Option<String>,
    #[serde(default)]
    disabled_skills: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SettingsDocument {
    pub(crate) settings: Settings,
    pub(crate) appearance: AppearanceSettings,
}

impl SettingsDocument {
    pub(super) fn from_value(value: Value) -> anyhow::Result<Self> {
        let mut wire: SettingsWire = serde_json::from_value(value.clone())?;
        let root = value.as_object();
        if !has_path(root, &["selected_model", "provider"]) {
            wire.selected_model.provider = wire.provider;
        }
        if !has_path(root, &["selected_model", "model"]) {
            wire.selected_model.model = wire.model;
        }
        if !has_path(root, &["selected_model", "thinking_level"]) {
            wire.selected_model.thinking_level = wire.thinking_level;
        }
        if !has_path(root, &["integrations", "herdr"]) && wire.integrations.herdr.is_default() {
            wire.integrations.herdr = wire.herdr;
        }
        if !has_path(root, &["skills", "disabled"]) && wire.skills.disabled.is_empty() {
            wire.skills.disabled = wire.disabled_skills;
        }
        let appearance = wire.appearance;
        let settings = Settings {
            fast: wire.fast,

            selected_model: wire.selected_model,
            openai_codex: wire.openai_codex,
            openai_responses: wire.openai_responses,
            no_color: wire.no_color,
            anthropic_cache_ttl: wire.anthropic_cache_ttl,
            file_autocomplete_respects_gitignore: wire.file_autocomplete_respects_gitignore,
            context: wire.context,
            session_titles: wire.session_titles,
            compaction: wire.compaction,
            tools: wire.tools,
            subagents: wire.subagents,
            models: wire.models,
            hooks: wire.hooks,
            instructions: wire.instructions,
            skills: wire.skills,
            custom_providers: wire.custom_providers,
            mcp_servers: wire.mcp_servers,
            lsp: wire.lsp,
            integrations: wire.integrations,
            tui: wire.tui,
            provider_stream: wire.provider_stream,
            ttsr: wire.ttsr,
            selected_primary_agent: wire.selected_primary_agent,
        };
        Ok(Self {
            settings,
            appearance,
        })
    }
}

impl<'de> Deserialize<'de> for Settings {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let value = Value::deserialize(deserializer)?;
        SettingsDocument::from_value(value)
            .map(|document| document.settings)
            .map_err(de::Error::custom)
    }
}
