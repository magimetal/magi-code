use schemars::JsonSchema;
use serde::{
    Deserialize, Serialize,
    de::{self, DeserializeOwned},
    ser::Serializer,
};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;

use super::{
    agent::{
        CompactionSettings, InstructionsSettings, IntegrationsSettings, ModelsSettings,
        SessionTitleSettings, SkillsSettings,
    },
    core::{
        AnthropicCacheTtl, AppearanceSettings, FastSettings, OpenAiCodexSettings,
        OpenAiResponsesSettings, SessionSettings, Settings,
    },
    helpers::default_file_autocomplete_respects_gitignore,
    providers::{ProviderStreamSettings, SelectedModelSettings, TtsrSettings},
    services::{LspSettings, McpServersSettings},
    tools::{
        AstGrepToolSettings, BashToolSettings, FindToolSettings, GrepToolSettings,
        HashEditToolSettings, ListFilesToolSettings, ReadToolSettings, RepoMapToolSettings,
        SubagentsToolSettings, ToolOutputCompressionSettings, ToolSettings, ViewImageToolSettings,
        WebExtractToolSettings, WriteToolSettings,
    },
};
use crate::config::{CustomProviderConfig, HookSettings};

pub(crate) const SETTINGS_SCHEMA_VERSION: u64 = 2;

const LEGACY_ROOT_KEYS: &[&str] = &[
    "selected_model",
    "provider",
    "model",
    "thinking_level",
    "no_color",
    "appearance",
    "fast",
    "openai_codex",
    "openai_responses",
    "anthropic_cache_ttl",
    "file_autocomplete_respects_gitignore",
    "context",
    "session_titles",
    "compaction",
    "tools",
    "subagents",
    "models",
    "hooks",
    "instructions",
    "skills",
    "custom_providers",
    "mcp_servers",
    "lsp",
    "integrations",
    "herdr",
    "tui",
    "provider_stream",
    "ttsr",
    "selected_primary_agent",
    "disabled_skills",
    "sessions",
    "schema_version",
];

#[allow(dead_code)]
fn default_session_retention_days() -> u64 {
    super::core::DEFAULT_SESSION_RETENTION_DAYS
}

#[allow(dead_code)]
#[derive(Default, JsonSchema)]
struct SettingsSchema {
    #[schemars(range(min = 2, max = 2))]
    pub schema_version: u64,
    #[serde(default)]
    pub agent: AgentSettingsSchema,
    #[serde(default)]
    pub providers: ProvidersSettingsSchema,
    #[serde(default)]
    pub capabilities: CapabilitiesSettingsSchema,
    #[serde(default)]
    pub knowledge: KnowledgeSettingsSchema,
    #[serde(default)]
    pub automation: AutomationSettingsSchema,
    #[serde(default)]
    pub sessions: SessionsSettingsSchema,
    #[serde(default)]
    pub interface: InterfaceSettingsSchema,
}

#[allow(dead_code)]
#[derive(Default, JsonSchema)]
struct AgentSettingsSchema {
    #[serde(default)]
    pub primary_agent: Option<String>,
    #[serde(default)]
    pub model: SelectedModelSettings,
    #[serde(default)]
    pub fast: FastSettings,
    #[serde(default)]
    pub context: Option<crate::context::ContextBudget>,
    #[serde(default)]
    pub compaction: CompactionSettings,
    #[serde(default)]
    pub subagents: AgentSubagentsSettingsSchema,
    #[serde(default)]
    pub reminders: TtsrSettings,
}

#[allow(dead_code)]
#[derive(Default, JsonSchema)]
struct AgentSubagentsSettingsSchema {
    #[serde(default)]
    pub disabled: Vec<String>,
    #[serde(default)]
    pub schema_validation_max_retries: Option<u64>,
    #[serde(default)]
    pub execution: SubagentsToolSettings,
}

#[allow(dead_code)]
#[derive(Default, JsonSchema)]
struct ProvidersSettingsSchema {
    #[serde(default)]
    pub openai_codex: OpenAiCodexSettings,
    #[serde(default)]
    pub openai_responses: OpenAiResponsesSettings,
    #[serde(default)]
    pub anthropic: AnthropicProviderSettingsSchema,
    #[serde(default)]
    pub custom: BTreeMap<String, CustomProviderConfig>,
    #[serde(default)]
    pub catalog: ModelsSettings,
    #[serde(default)]
    pub streaming: ProviderStreamSettings,
}

#[allow(dead_code)]
#[derive(Default, JsonSchema)]
struct AnthropicProviderSettingsSchema {
    #[serde(default)]
    pub cache_ttl: Option<AnthropicCacheTtl>,
}

#[allow(dead_code)]
#[derive(Default, JsonSchema)]
struct CapabilitiesSettingsSchema {
    #[serde(default)]
    pub tools: ToolCapabilitiesSettingsSchema,
    #[serde(default)]
    pub mcp: McpServersSettings,
    #[serde(default)]
    pub lsp: LspSettings,
}

#[allow(dead_code)]
#[derive(Default, JsonSchema)]
struct ToolCapabilitiesSettingsSchema {
    #[serde(default)]
    pub read: ReadToolSettings,
    #[serde(default)]
    pub view_image: ViewImageToolSettings,
    #[serde(default)]
    pub hash_edit: HashEditToolSettings,
    #[serde(default)]
    pub write: WriteToolSettings,
    #[serde(default)]
    pub grep: GrepToolSettings,
    #[serde(default)]
    pub find: FindToolSettings,
    #[serde(default)]
    pub list_files: ListFilesToolSettings,
    #[serde(default)]
    pub repo_map: RepoMapToolSettings,
    #[serde(default)]
    pub ast_grep: AstGrepToolSettings,
    #[serde(default)]
    pub web_extract: WebExtractToolSettings,
    #[serde(default)]
    pub bash: BashToolSettings,
    #[serde(default)]
    pub output_compression: ToolOutputCompressionSettings,
    #[serde(default)]
    pub disabled: Vec<String>,
}

#[allow(dead_code)]
#[derive(Default, JsonSchema)]
struct KnowledgeSettingsSchema {
    #[serde(default)]
    pub instructions: InstructionsSettings,
    #[serde(default)]
    pub skills: SkillsSettings,
}

#[allow(dead_code)]
#[derive(Default, JsonSchema)]
struct AutomationSettingsSchema {
    #[serde(default)]
    pub hooks: HookSettings,
    #[serde(default)]
    pub integrations: IntegrationsSettings,
}

#[allow(dead_code)]
#[derive(Default, JsonSchema)]
struct SessionsSettingsSchema {
    #[serde(default = "default_session_retention_days")]
    pub retention_days: u64,
    #[serde(default)]
    pub titles: SessionTitleSettings,
}

#[allow(dead_code)]
#[derive(Default, JsonSchema)]
struct InterfaceSettingsSchema {
    #[serde(default)]
    pub appearance: AppearanceSettings,
    #[serde(default)]
    pub no_color: Option<bool>,
    #[serde(default)]
    pub tui: InterfaceTuiSettingsSchema,
}

#[allow(dead_code)]
#[derive(Default, JsonSchema)]
struct InterfaceTuiSettingsSchema {
    #[serde(default)]
    #[schemars(range(min = 1, max = 50))]
    pub subagent_card_rows: Option<usize>,
    #[serde(default)]
    pub paste_submit_policy: crate::config::PasteSubmitPolicy,

    #[serde(default)]
    pub autocomplete: AutocompleteSettingsSchema,
}

#[allow(dead_code)]
#[derive(Default, JsonSchema)]
struct AutocompleteSettingsSchema {
    #[serde(default = "default_file_autocomplete_respects_gitignore")]
    pub respects_gitignore: bool,
}

impl JsonSchema for Settings {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "Settings".into()
    }

    fn json_schema(generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
        SettingsSchema::json_schema(generator)
    }
}

impl Serialize for Settings {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let value = canonical_settings_value(self).map_err(serde::ser::Error::custom)?;
        value.serialize(serializer)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SettingsDocument {
    pub(crate) settings: Settings,
    pub(crate) appearance: AppearanceSettings,
}

impl SettingsDocument {
    pub(super) fn from_value(value: Value) -> anyhow::Result<Self> {
        let normalized = migrate_settings_value(value)?;
        let settings = settings_from_normalized_value(&normalized)?;
        let root = normalized
            .as_object()
            .ok_or_else(|| anyhow::anyhow!("settings must be a JSON object"))?;
        let interface = group_object(root, "interface", "interface")?;
        let appearance = parse_group(interface, "appearance")?;
        Ok(Self {
            settings,
            appearance,
        })
    }
}

pub(crate) fn session_settings_from_value(value: &Value) -> anyhow::Result<SessionSettings> {
    let normalized = migrate_settings_value(value.clone())?;
    let root = normalized
        .as_object()
        .ok_or_else(|| anyhow::anyhow!("settings must be a JSON object"))?;
    let sessions = group_object(root, "sessions", "sessions")?;
    if sessions.is_empty() {
        Ok(SessionSettings::default())
    } else {
        serde_json::from_value(Value::Object(sessions.clone())).map_err(Into::into)
    }
}

pub(super) fn canonical_settings_value(settings: &Settings) -> anyhow::Result<Value> {
    let mut root = Map::new();
    root.insert(
        "schema_version".to_string(),
        Value::Number(SETTINGS_SCHEMA_VERSION.into()),
    );

    let mut agent = Map::new();
    let model = serde_json::to_value(&settings.selected_model)?;
    if !settings.selected_model.is_default() {
        agent.insert("model".to_string(), model);
    }
    if settings.selected_primary_agent.is_some() {
        agent.insert(
            "primary_agent".to_string(),
            serde_json::to_value(&settings.selected_primary_agent)?,
        );
    }
    let fast = serde_json::to_value(&settings.fast)?;
    if !settings.fast.is_default() {
        agent.insert("fast".to_string(), fast);
    }
    if let Some(context) = &settings.context {
        agent.insert("context".to_string(), serde_json::to_value(context)?);
    }
    let compaction = serde_json::to_value(&settings.compaction)?;
    if !settings.compaction.is_default() {
        agent.insert("compaction".to_string(), compaction);
    }
    let mut subagents = serde_json::to_value(&settings.subagents)?;
    if settings.tools.subagents != SubagentsToolSettings::default() {
        ensure_object(&mut subagents, "agent.subagents")?.insert(
            "execution".to_string(),
            serde_json::to_value(&settings.tools.subagents)?,
        );
    }
    if !value_is_empty_object(&subagents) {
        agent.insert("subagents".to_string(), subagents);
    }
    let reminders = serde_json::to_value(&settings.ttsr)?;
    if !settings.ttsr.is_default() {
        agent.insert("reminders".to_string(), reminders);
    }
    if !agent.is_empty() {
        root.insert("agent".to_string(), Value::Object(agent));
    }

    let mut providers = Map::new();
    let openai_codex = serde_json::to_value(&settings.openai_codex)?;
    if !settings.openai_codex.is_default() {
        providers.insert("openai_codex".to_string(), openai_codex);
    }
    let openai_responses = serde_json::to_value(&settings.openai_responses)?;
    if !settings.openai_responses.is_default() {
        providers.insert("openai_responses".to_string(), openai_responses);
    }
    if let Some(cache_ttl) = settings.anthropic_cache_ttl {
        providers.insert("anthropic".to_string(), json!({"cache_ttl": cache_ttl}));
    }
    if !settings.custom_providers.is_empty() {
        providers.insert(
            "custom".to_string(),
            serde_json::to_value(&settings.custom_providers)?,
        );
    }
    let catalog = serde_json::to_value(&settings.models)?;
    if !settings.models.is_default() {
        providers.insert("catalog".to_string(), catalog);
    }
    let streaming = serde_json::to_value(&settings.provider_stream)?;
    if !settings.provider_stream.is_default() {
        providers.insert("streaming".to_string(), streaming);
    }
    if !providers.is_empty() {
        root.insert("providers".to_string(), Value::Object(providers));
    }

    let mut capabilities = Map::new();
    let mut tools = serde_json::to_value(&settings.tools)?;
    if let Some(tools_object) = tools.as_object_mut() {
        tools_object.remove("subagents");
        tools_object.remove("parallel_subagents");
        tools_object.remove("ffgrep");
        tools_object.remove("fffind");
    }
    if !value_is_empty_object(&tools) {
        capabilities.insert("tools".to_string(), tools);
    }
    if !settings.mcp_servers.is_empty() {
        capabilities.insert(
            "mcp".to_string(),
            serde_json::to_value(&settings.mcp_servers)?,
        );
    }
    if !settings.lsp.is_default() {
        capabilities.insert("lsp".to_string(), serde_json::to_value(&settings.lsp)?);
    }
    if !capabilities.is_empty() {
        root.insert("capabilities".to_string(), Value::Object(capabilities));
    }

    let mut knowledge = Map::new();
    let instructions = serde_json::to_value(&settings.instructions)?;
    if !settings.instructions.is_default() {
        knowledge.insert("instructions".to_string(), instructions);
    }
    let skills = serde_json::to_value(&settings.skills)?;
    if !settings.skills.is_default() {
        knowledge.insert("skills".to_string(), skills);
    }
    if !knowledge.is_empty() {
        root.insert("knowledge".to_string(), Value::Object(knowledge));
    }

    let mut automation = Map::new();
    let hooks = serde_json::to_value(&settings.hooks)?;
    if !settings.hooks.is_default() {
        automation.insert("hooks".to_string(), hooks);
    }
    let integrations = serde_json::to_value(&settings.integrations)?;
    if !settings.integrations.is_default() {
        automation.insert("integrations".to_string(), integrations);
    }
    if !automation.is_empty() {
        root.insert("automation".to_string(), Value::Object(automation));
    }

    if !settings.session_titles.is_default() {
        root.insert(
            "sessions".to_string(),
            json!({"titles": serde_json::to_value(&settings.session_titles)?}),
        );
    }

    let mut interface = Map::new();
    if settings.no_color.is_some() {
        interface.insert(
            "no_color".to_string(),
            serde_json::to_value(settings.no_color)?,
        );
    }
    let mut tui = serde_json::to_value(&settings.tui)?;
    set_autocomplete_value(&mut tui, settings.file_autocomplete_respects_gitignore)?;
    if !settings.tui.is_default() || !settings.file_autocomplete_respects_gitignore {
        interface.insert("tui".to_string(), tui);
    }
    if !interface.is_empty() {
        root.insert("interface".to_string(), Value::Object(interface));
    }

    Ok(Value::Object(root))
}

pub(crate) fn migrate_settings_value(value: Value) -> anyhow::Result<Value> {
    let Some(object) = value.as_object() else {
        return Ok(value);
    };
    match settings_schema_version(object)? {
        None | Some(1) | Some(SETTINGS_SCHEMA_VERSION) => migrate_to_v2(value),
        Some(version) => anyhow::bail!(
            "unsupported settings schema_version {version}; expected 1 or {SETTINGS_SCHEMA_VERSION}"
        ),
    }
}

fn settings_schema_version(object: &Map<String, Value>) -> anyhow::Result<Option<u64>> {
    let Some(value) = object.get("schema_version") else {
        return Ok(None);
    };
    let Some(number) = value.as_u64() else {
        anyhow::bail!("settings schema_version must be an integer")
    };
    Ok(Some(number))
}

fn migrate_to_v2(value: Value) -> anyhow::Result<Value> {
    let source = value
        .as_object()
        .ok_or_else(|| anyhow::anyhow!("settings must be a JSON object"))?;
    let mut target = Map::new();
    for (key, value) in source {
        if !LEGACY_ROOT_KEYS.contains(&key.as_str()) {
            target.insert(key.clone(), value.clone());
        }
    }

    let mut agent = Map::new();
    let mut model = source
        .get("selected_model")
        .cloned()
        .unwrap_or_else(|| json!({}));
    if let Some(model_object) = model.as_object_mut() {
        copy_if_absent(model_object, "provider", source.get("provider"));
        copy_if_absent(model_object, "model", source.get("model"));
        copy_if_absent(model_object, "thinking_level", source.get("thinking_level"));
    }
    if source.contains_key("selected_model")
        || source.contains_key("provider")
        || source.contains_key("model")
        || source.contains_key("thinking_level")
    {
        agent.insert("model".to_string(), model);
    }
    copy_group_if_present(
        &mut agent,
        "primary_agent",
        source,
        "selected_primary_agent",
    );
    copy_group_if_present(&mut agent, "fast", source, "fast");
    copy_group_if_present(&mut agent, "context", source, "context");
    copy_group_if_present(&mut agent, "compaction", source, "compaction");
    copy_group_if_present(&mut agent, "reminders", source, "ttsr");
    copy_group_if_present(&mut agent, "subagents", source, "subagents");
    if !agent.is_empty() {
        merge_group(&mut target, "agent", Value::Object(agent));
    }

    let mut providers = Map::new();
    copy_group_if_present(&mut providers, "openai_codex", source, "openai_codex");
    copy_group_if_present(
        &mut providers,
        "openai_responses",
        source,
        "openai_responses",
    );
    if source.contains_key("anthropic_cache_ttl") {
        providers.insert(
            "anthropic".to_string(),
            json!({"cache_ttl": source["anthropic_cache_ttl"].clone()}),
        );
    }
    copy_group_if_present(&mut providers, "custom", source, "custom_providers");
    copy_group_if_present(&mut providers, "catalog", source, "models");
    copy_group_if_present(&mut providers, "streaming", source, "provider_stream");
    if !providers.is_empty() {
        merge_group(&mut target, "providers", Value::Object(providers));
    }

    let mut capabilities = Map::new();
    copy_group_if_present(&mut capabilities, "tools", source, "tools");
    copy_group_if_present(&mut capabilities, "mcp", source, "mcp_servers");
    copy_group_if_present(&mut capabilities, "lsp", source, "lsp");
    if !capabilities.is_empty() {
        merge_group(&mut target, "capabilities", Value::Object(capabilities));
    }

    let mut knowledge = Map::new();
    copy_group_if_present(&mut knowledge, "instructions", source, "instructions");
    let mut skills = source.get("skills").cloned().unwrap_or_else(|| json!({}));
    merge_object_field_if_missing(&mut skills, "disabled", source.get("disabled_skills"));
    if source.contains_key("skills") || source.contains_key("disabled_skills") {
        knowledge.insert("skills".to_string(), skills);
    }
    if !knowledge.is_empty() {
        merge_group(&mut target, "knowledge", Value::Object(knowledge));
    }

    let mut automation = Map::new();
    copy_group_if_present(&mut automation, "hooks", source, "hooks");
    let mut integrations = source
        .get("integrations")
        .cloned()
        .unwrap_or_else(|| json!({}));
    merge_object_field_if_missing(&mut integrations, "herdr", source.get("herdr"));
    if source.contains_key("integrations") || source.contains_key("herdr") {
        automation.insert("integrations".to_string(), integrations);
    }
    if !automation.is_empty() {
        merge_group(&mut target, "automation", Value::Object(automation));
    }

    let mut sessions = source.get("sessions").cloned().unwrap_or_else(|| json!({}));
    merge_object_field_if_missing(&mut sessions, "titles", source.get("session_titles"));
    if source.contains_key("sessions") || source.contains_key("session_titles") {
        merge_group(&mut target, "sessions", sessions);
    }

    let mut interface = Map::new();
    copy_group_if_present(&mut interface, "appearance", source, "appearance");
    copy_group_if_present(&mut interface, "no_color", source, "no_color");
    let mut tui = source.get("tui").cloned().unwrap_or_else(|| json!({}));
    if source.contains_key("file_autocomplete_respects_gitignore") {
        let autocomplete = tui.as_object_mut().map(|object| {
            object
                .entry("autocomplete".to_string())
                .or_insert_with(|| json!({}))
        });
        if let Some(autocomplete) = autocomplete {
            copy_if_absent(
                autocomplete
                    .as_object_mut()
                    .ok_or_else(|| anyhow::anyhow!("tui.autocomplete must be a JSON object"))?,
                "respects_gitignore",
                source.get("file_autocomplete_respects_gitignore"),
            );
        }
    }
    if source.contains_key("tui") || source.contains_key("file_autocomplete_respects_gitignore") {
        interface.insert("tui".to_string(), tui);
    }
    if !interface.is_empty() {
        merge_group(&mut target, "interface", Value::Object(interface));
    }

    let canonical_subagents = source
        .get("agent")
        .and_then(Value::as_object)
        .and_then(|agent| agent.get("subagents"));
    normalize_canonical_paths(&mut target, canonical_subagents);
    target.insert(
        "schema_version".to_string(),
        Value::Number(SETTINGS_SCHEMA_VERSION.into()),
    );
    Ok(Value::Object(target))
}

fn normalize_canonical_paths(root: &mut Map<String, Value>, canonical_subagents: Option<&Value>) {
    let mut execution = None;
    if let Some(capabilities) = root.get_mut("capabilities").and_then(Value::as_object_mut)
        && let Some(tools) = capabilities.get_mut("tools").and_then(Value::as_object_mut)
    {
        execution = normalize_tool_aliases(tools);
    }

    let Some(execution) = execution else {
        return;
    };
    if !root.contains_key("agent") {
        root.insert(
            "agent".to_string(),
            json!({"subagents": {"execution": execution}}),
        );
        return;
    }

    let Some(agent) = root.get_mut("agent").and_then(Value::as_object_mut) else {
        return;
    };
    if agent.is_empty()
        || canonical_subagents.is_some_and(|value| value.as_object().is_some_and(Map::is_empty))
        || canonical_subagents.is_some_and(|value| !value.is_object())
    {
        return;
    }
    let subagents = agent
        .entry("subagents".to_string())
        .or_insert_with(|| json!({}));
    let Some(subagents) = subagents.as_object_mut() else {
        return;
    };
    match subagents.get_mut("execution") {
        Some(existing) => merge_missing(existing, &execution),
        None => {
            subagents.insert("execution".to_string(), execution);
        }
    }
}

fn merge_group(target: &mut Map<String, Value>, key: &str, value: Value) {
    if let Some(existing) = target.get_mut(key) {
        merge_missing(existing, &value);
    } else {
        target.insert(key.to_string(), value);
    }
}

fn merge_missing(target: &mut Value, source: &Value) {
    let (Value::Object(target), Value::Object(source)) = (target, source) else {
        return;
    };
    // An explicitly present empty object is still a value. Do not refill it
    // from a legacy alias or an older spelling during migration.
    if target.is_empty() {
        return;
    }
    for (key, value) in source {
        match target.get_mut(key) {
            Some(existing) => merge_missing(existing, value),
            None => {
                target.insert(key.clone(), value.clone());
            }
        }
    }
}

fn copy_group_if_present(
    target: &mut Map<String, Value>,
    target_key: &str,
    source: &Map<String, Value>,
    source_key: &str,
) {
    if let Some(value) = source.get(source_key) {
        target.insert(target_key.to_string(), value.clone());
    }
}

fn normalize_tool_aliases(tools: &mut Map<String, Value>) -> Option<Value> {
    merge_tool_alias(tools, "grep", "ffgrep");
    merge_tool_alias(tools, "find", "fffind");
    take_tool_alias(tools, "subagents", "parallel_subagents")
}

fn merge_tool_alias(tools: &mut Map<String, Value>, canonical: &str, alias: &str) {
    let Some(alias_value) = tools.remove(alias) else {
        return;
    };
    if let Some(canonical_value) = tools.get_mut(canonical) {
        merge_missing(canonical_value, &alias_value);
    } else {
        tools.insert(canonical.to_string(), alias_value);
    }
}

fn take_tool_alias(tools: &mut Map<String, Value>, canonical: &str, alias: &str) -> Option<Value> {
    let canonical_value = tools.remove(canonical);
    let alias_value = tools.remove(alias);
    match (canonical_value, alias_value) {
        (Some(mut canonical_value), Some(alias_value)) => {
            merge_missing(&mut canonical_value, &alias_value);
            Some(canonical_value)
        }
        (Some(canonical_value), None) | (None, Some(canonical_value)) => Some(canonical_value),
        (None, None) => None,
    }
}

fn merge_object_field_if_missing(target: &mut Value, key: &str, source: Option<&Value>) {
    let Some(source) = source else {
        return;
    };
    let Some(target) = target.as_object_mut() else {
        return;
    };
    match target.get_mut(key) {
        Some(existing) => merge_missing(existing, source),
        None => {
            target.insert(key.to_string(), source.clone());
        }
    }
}

fn copy_if_absent(target: &mut Map<String, Value>, key: &str, value: Option<&Value>) {
    if !target.contains_key(key)
        && let Some(value) = value
    {
        target.insert(key.to_string(), value.clone());
    }
}

fn settings_from_normalized_value(value: &Value) -> anyhow::Result<Settings> {
    let root = value
        .as_object()
        .ok_or_else(|| anyhow::anyhow!("settings must be a JSON object"))?;
    let agent = group_object(root, "agent", "agent")?;
    let providers = group_object(root, "providers", "providers")?;
    let capabilities = group_object(root, "capabilities", "capabilities")?;
    let knowledge = group_object(root, "knowledge", "knowledge")?;
    let automation = group_object(root, "automation", "automation")?;
    let sessions = group_object(root, "sessions", "sessions")?;
    let interface = group_object(root, "interface", "interface")?;

    let mut subagents_value = group_value(agent, "subagents");
    let execution = subagents_value
        .as_object_mut()
        .and_then(|object| object.remove("execution"));
    let subagents = parse_value_or_default(&subagents_value)?;

    let mut tools: ToolSettings = parse_group(capabilities, "tools")?;
    if let Some(execution) = execution {
        tools.subagents = serde_json::from_value(execution)
            .map_err(|error| anyhow::anyhow!("invalid agent.subagents.execution: {error}"))?;
    }

    let no_color = parse_group(interface, "no_color")?;
    let tui_group = group_object(interface, "tui", "interface.tui")?;
    let file_autocomplete_respects_gitignore = match tui_group
        .get("autocomplete")
        .map(|value| group_object_from_value(value, "interface.tui.autocomplete"))
        .transpose()?
    {
        Some(autocomplete) => parse_group_or_default(autocomplete, "respects_gitignore", true)?,
        None => default_file_autocomplete_respects_gitignore(),
    };

    let anthropic = group_object(providers, "anthropic", "providers.anthropic")?;
    let anthropic_cache_ttl = parse_group(anthropic, "cache_ttl")?;

    let settings = Settings {
        selected_model: parse_group(agent, "model")?,
        fast: parse_group(agent, "fast")?,
        openai_codex: parse_group(providers, "openai_codex")?,
        openai_responses: parse_group(providers, "openai_responses")?,
        no_color,
        anthropic_cache_ttl,
        file_autocomplete_respects_gitignore,
        context: parse_group(agent, "context")?,
        session_titles: parse_group(sessions, "titles")?,
        compaction: parse_group(agent, "compaction")?,
        tools,
        subagents,
        models: parse_group(providers, "catalog")?,
        hooks: parse_group(automation, "hooks")?,
        instructions: parse_group(knowledge, "instructions")?,
        skills: parse_group(knowledge, "skills")?,
        custom_providers: parse_group(providers, "custom")?,
        mcp_servers: parse_group(capabilities, "mcp")?,
        lsp: parse_group(capabilities, "lsp")?,
        integrations: parse_group(automation, "integrations")?,
        tui: parse_group(interface, "tui")?,
        provider_stream: parse_group(providers, "streaming")?,
        ttsr: parse_group(agent, "reminders")?,
        selected_primary_agent: parse_group(agent, "primary_agent")?,
    };
    Ok(settings)
}

fn group_value(parent: &Map<String, Value>, key: &str) -> Value {
    parent.get(key).cloned().unwrap_or_else(|| json!({}))
}

fn group_object<'a>(
    parent: &'a Map<String, Value>,
    key: &str,
    path: &str,
) -> anyhow::Result<&'a Map<String, Value>> {
    match parent.get(key) {
        None => Ok(empty_object()),
        Some(value) => value
            .as_object()
            .ok_or_else(|| anyhow::anyhow!("{path} must be a JSON object")),
    }
}

fn group_object_from_value<'a>(
    value: &'a Value,
    path: &str,
) -> anyhow::Result<&'a Map<String, Value>> {
    value
        .as_object()
        .ok_or_else(|| anyhow::anyhow!("{path} must be a JSON object"))
}

fn empty_object() -> &'static Map<String, Value> {
    static EMPTY: std::sync::OnceLock<Map<String, Value>> = std::sync::OnceLock::new();
    EMPTY.get_or_init(Map::new)
}

fn parse_group<T>(parent: &Map<String, Value>, key: &str) -> anyhow::Result<T>
where
    T: DeserializeOwned + Default,
{
    parent
        .get(key)
        .map(|value| serde_json::from_value(value.clone()))
        .transpose()?
        .map_or_else(|| Ok(T::default()), Ok)
}

fn parse_group_or_default<T>(
    parent: &Map<String, Value>,
    key: &str,
    default: T,
) -> anyhow::Result<T>
where
    T: DeserializeOwned,
{
    parent
        .get(key)
        .map(|value| serde_json::from_value(value.clone()))
        .transpose()?
        .map_or(Ok(default), Ok)
}

fn parse_value_or_default<T>(value: &Value) -> anyhow::Result<T>
where
    T: DeserializeOwned + Default,
{
    if value.is_object() && value.as_object().is_some_and(Map::is_empty) {
        Ok(T::default())
    } else {
        serde_json::from_value(value.clone()).map_err(Into::into)
    }
}

fn value_is_empty_object(value: &Value) -> bool {
    value.as_object().is_some_and(Map::is_empty)
}

fn ensure_object<'a>(
    value: &'a mut Value,
    path: &str,
) -> anyhow::Result<&'a mut Map<String, Value>> {
    value
        .as_object_mut()
        .ok_or_else(|| anyhow::anyhow!("{path} must be a JSON object"))
}

fn set_autocomplete_value(value: &mut Value, respects_gitignore: bool) -> anyhow::Result<()> {
    let object = ensure_object(value, "interface.tui")?;
    let autocomplete = object
        .entry("autocomplete".to_string())
        .or_insert_with(|| json!({}));
    let autocomplete_object = ensure_object(autocomplete, "interface.tui.autocomplete")?;
    if respects_gitignore {
        autocomplete_object.remove("respects_gitignore");
    } else {
        autocomplete_object.insert("respects_gitignore".to_string(), Value::Bool(false));
    }
    if autocomplete_object.is_empty() {
        object.remove("autocomplete");
    }
    Ok(())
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
