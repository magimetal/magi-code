mod custom_provider_config;

use crate::{
    persistence::{atomic_write, atomic_write_with_permissions},
    thinking::ThinkingLevel,
};
use custom_provider_config::validate_custom_provider_settings;
pub use custom_provider_config::{
    derive_custom_provider_id, looks_like_secret_value, make_custom_provider_config,
    normalize_custom_provider_base_url, validate_custom_provider_id, validate_env_var_name,
    validate_optional_env_var_name,
};
use serde::{Deserialize, Deserializer, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    env, fmt, fs,
    path::{Path, PathBuf},
};

const MC_HOME_ENV: &str = "MC_HOME";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McPaths {
    pub root: PathBuf,
    pub cache: PathBuf,
    pub state: PathBuf,
    pub sessions: PathBuf,
    pub skills: PathBuf,
    pub prompts: PathBuf,
    pub subagents: PathBuf,
    pub primary_agents: PathBuf,
    pub user_agents: PathBuf,
    pub settings_file: PathBuf,
    pub auth_file: PathBuf,
}

impl McPaths {
    pub fn resolve() -> anyhow::Result<Self> {
        let root = match env::var_os(MC_HOME_ENV) {
            Some(value) => PathBuf::from(value),
            None => dirs::home_dir()
                .ok_or_else(|| anyhow::anyhow!("could not resolve home directory for ~/.mc"))?
                .join(".mc"),
        };
        Ok(Self::from_root(root))
    }

    pub fn from_root(root: PathBuf) -> Self {
        Self {
            cache: root.join("cache"),
            state: root.join("state"),
            sessions: root.join("sessions"),
            skills: root.join("skills"),
            prompts: root.join("prompts"),
            subagents: root.join("subagents"),
            primary_agents: root.join("primary-agents"),
            user_agents: root.join("AGENTS.md"),
            settings_file: root.join("settings.json"),
            auth_file: root.join("auth.json"),
            root,
        }
    }

    pub fn ensure_runtime_dirs(&self) -> anyhow::Result<()> {
        fs::create_dir_all(&self.cache)?;
        fs::create_dir_all(&self.state)?;
        fs::create_dir_all(&self.sessions)?;
        Ok(())
    }
}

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
    #[serde(
        default,
        skip_serializing_if = "crate::tools::ToolSettings::is_default"
    )]
    pub tools: crate::tools::ToolSettings,
    #[serde(default, skip_serializing_if = "HookSettings::is_default")]
    pub hooks: HookSettings,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub custom_providers: BTreeMap<String, CustomProviderConfig>,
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
            tools: crate::tools::ToolSettings::default(),
            hooks: HookSettings::default(),
            custom_providers: BTreeMap::new(),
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

const HOOK_DEFAULT_TIMEOUT_SECONDS: u64 = 5;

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

const HOOK_MAX_TIMEOUT_SECONDS: u64 = 60;
const HOOK_DEFAULT_OUTPUT_MAX_BYTES: usize = 8192;
const HOOK_MAX_OUTPUT_MAX_BYTES: usize = 65536;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct HookSettings {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub payload: HookPayloadMode,
    #[serde(default = "default_hook_timeout_seconds")]
    pub timeout_seconds: u64,
    #[serde(default = "default_hook_output_max_bytes")]
    pub stdout_max_bytes: usize,
    #[serde(default = "default_hook_output_max_bytes")]
    pub stderr_max_bytes: usize,
    #[serde(default)]
    pub failure_policy: HookFailurePolicy,
    #[serde(default, deserialize_with = "deserialize_hook_definitions")]
    pub before_tool: Vec<HookDefinition>,
    #[serde(default, deserialize_with = "deserialize_after_hook_definitions")]
    pub after_tool: Vec<HookDefinition>,
}

impl Default for HookSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            payload: HookPayloadMode::Redacted,
            timeout_seconds: HOOK_DEFAULT_TIMEOUT_SECONDS,
            stdout_max_bytes: HOOK_DEFAULT_OUTPUT_MAX_BYTES,
            stderr_max_bytes: HOOK_DEFAULT_OUTPUT_MAX_BYTES,
            failure_policy: HookFailurePolicy::Warn,
            before_tool: Vec::new(),
            after_tool: Vec::new(),
        }
    }
}

impl HookSettings {
    pub fn is_default(&self) -> bool {
        self == &Self::default()
    }

    fn validate(&self) -> Result<(), String> {
        validate_hook_timeout(self.timeout_seconds)?;
        validate_hook_output_limit(self.stdout_max_bytes, "stdout_max_bytes")?;
        validate_hook_output_limit(self.stderr_max_bytes, "stderr_max_bytes")?;
        for hook in &self.before_tool {
            hook.validate(false)?;
        }
        for hook in &self.after_tool {
            hook.validate(true)?;
            if hook.failure_policy.unwrap_or(self.failure_policy) == HookFailurePolicy::Block {
                return Err(
                    "hook failure_policy 'block' is valid only for before_tool hooks".to_string(),
                );
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum HookPayloadMode {
    #[default]
    Redacted,
    Full,
}

impl HookPayloadMode {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Redacted => "redacted",
            Self::Full => "full",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum HookFailurePolicy {
    Ignore,
    #[default]
    Warn,
    Block,
    Fail,
}

impl HookFailurePolicy {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Ignore => "ignore",
            Self::Warn => "warn",
            Self::Block => "block",
            Self::Fail => "fail",
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct HookDefinition {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    pub command: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub payload: Option<HookPayloadMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure_policy: Option<HookFailurePolicy>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_seconds: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stdout_max_bytes: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stderr_max_bytes: Option<usize>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub include_tools: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub exclude_tools: Vec<String>,
}

impl HookDefinition {
    pub(crate) fn effective_label(&self) -> String {
        self.label
            .as_deref()
            .map(str::trim)
            .filter(|label| !label.is_empty())
            .unwrap_or("hook")
            .to_string()
    }

    pub(crate) fn matches_tool(&self, tool_name: &str) -> bool {
        (self.include_tools.is_empty() || self.include_tools.iter().any(|tool| tool == tool_name))
            && !self.exclude_tools.iter().any(|tool| tool == tool_name)
    }

    fn validate(&self, after: bool) -> Result<(), String> {
        if self.command.trim().is_empty() {
            return Err("hook command must be non-empty".to_string());
        }
        if after && self.failure_policy == Some(HookFailurePolicy::Block) {
            return Err(
                "hook failure_policy 'block' is valid only for before_tool hooks".to_string(),
            );
        }
        if let Some(timeout) = self.timeout_seconds {
            validate_hook_timeout(timeout)?;
        }
        if let Some(limit) = self.stdout_max_bytes {
            validate_hook_output_limit(limit, "stdout_max_bytes")?;
        }
        if let Some(limit) = self.stderr_max_bytes {
            validate_hook_output_limit(limit, "stderr_max_bytes")?;
        }
        Ok(())
    }
}

fn default_hook_timeout_seconds() -> u64 {
    HOOK_DEFAULT_TIMEOUT_SECONDS
}

fn default_hook_output_max_bytes() -> usize {
    HOOK_DEFAULT_OUTPUT_MAX_BYTES
}

fn validate_hook_timeout(value: u64) -> Result<(), String> {
    if (1..=HOOK_MAX_TIMEOUT_SECONDS).contains(&value) {
        Ok(())
    } else {
        Err(format!(
            "hooks timeout_seconds must be between 1 and {HOOK_MAX_TIMEOUT_SECONDS}"
        ))
    }
}

fn validate_hook_output_limit(value: usize, field: &str) -> Result<(), String> {
    if (1..=HOOK_MAX_OUTPUT_MAX_BYTES).contains(&value) {
        Ok(())
    } else {
        Err(format!(
            "hooks {field} must be between 1 and {HOOK_MAX_OUTPUT_MAX_BYTES}"
        ))
    }
}

fn deserialize_hook_definitions<'de, D>(deserializer: D) -> Result<Vec<HookDefinition>, D::Error>
where
    D: Deserializer<'de>,
{
    let hooks = Vec::<HookDefinition>::deserialize(deserializer)?;
    for hook in &hooks {
        hook.validate(false).map_err(serde::de::Error::custom)?;
    }
    Ok(hooks)
}

fn deserialize_after_hook_definitions<'de, D>(
    deserializer: D,
) -> Result<Vec<HookDefinition>, D::Error>
where
    D: Deserializer<'de>,
{
    let hooks = Vec::<HookDefinition>::deserialize(deserializer)?;
    for hook in &hooks {
        hook.validate(true).map_err(serde::de::Error::custom)?;
    }
    Ok(hooks)
}

impl<'de> Deserialize<'de> for HookSettings {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        #[derive(Deserialize)]
        struct RawHookSettings {
            #[serde(default)]
            enabled: bool,
            #[serde(default)]
            payload: HookPayloadMode,
            #[serde(default = "default_hook_timeout_seconds")]
            timeout_seconds: u64,
            #[serde(default = "default_hook_output_max_bytes")]
            stdout_max_bytes: usize,
            #[serde(default = "default_hook_output_max_bytes")]
            stderr_max_bytes: usize,
            #[serde(default)]
            failure_policy: HookFailurePolicy,
            #[serde(default, deserialize_with = "deserialize_hook_definitions")]
            before_tool: Vec<HookDefinition>,
            #[serde(default, deserialize_with = "deserialize_after_hook_definitions")]
            after_tool: Vec<HookDefinition>,
        }
        let raw = RawHookSettings::deserialize(deserializer)?;
        let settings = HookSettings {
            enabled: raw.enabled,
            payload: raw.payload,
            timeout_seconds: raw.timeout_seconds,
            stdout_max_bytes: raw.stdout_max_bytes,
            stderr_max_bytes: raw.stderr_max_bytes,
            failure_policy: raw.failure_policy,
            before_tool: raw.before_tool,
            after_tool: raw.after_tool,
        };
        settings.validate().map_err(serde::de::Error::custom)?;
        Ok(settings)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CustomProviderConfig {
    pub label: String,
    pub base_url: String,
    #[serde(
        default,
        deserialize_with = "deserialize_optional_env_var",
        skip_serializing_if = "Option::is_none"
    )]
    pub api_key_env_var: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomProviderRegistration {
    pub id: String,
    pub config: CustomProviderConfig,
}

#[derive(Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Auth {
    #[serde(default)]
    pub api_key: Option<String>,
    #[serde(flatten)]
    pub providers: BTreeMap<String, AuthProviderRecord>,
}

impl fmt::Debug for Auth {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Auth")
            .field("api_key", &self.api_key.as_ref().map(|_| "<redacted>"))
            .field("providers", &self.providers)
            .finish()
    }
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "type")]
pub enum AuthProviderRecord {
    #[serde(rename = "api_key")]
    ApiKey { key: String },
    #[serde(rename = "oauth")]
    OAuth {
        access: String,
        #[serde(default)]
        refresh: Option<String>,
        #[serde(default)]
        expires: Option<i64>,
        #[serde(default, rename = "accountId")]
        account_id: Option<String>,
    },
}

impl fmt::Debug for AuthProviderRecord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ApiKey { .. } => f
                .debug_struct("ApiKey")
                .field("key", &"<redacted>")
                .finish(),
            Self::OAuth {
                refresh, expires, ..
            } => f
                .debug_struct("OAuth")
                .field("access", &"<redacted>")
                .field("refresh", &refresh.as_ref().map(|_| "<redacted>"))
                .field("expires", expires)
                .field("account_id", &"<redacted>")
                .finish(),
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
pub enum ProviderCredential {
    ApiKey {
        key: String,
    },
    OAuth {
        access: String,
        account_id: Option<String>,
    },
    NoAuth,
}

impl fmt::Debug for ProviderCredential {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ApiKey { .. } => f
                .debug_struct("ApiKey")
                .field("key", &"<redacted>")
                .finish(),
            Self::OAuth { account_id, .. } => f
                .debug_struct("OAuth")
                .field("access", &"<redacted>")
                .field("account_id", &account_id.as_ref().map(|_| "<redacted>"))
                .finish(),
            Self::NoAuth => f.debug_struct("NoAuth").finish(),
        }
    }
}

impl ProviderCredential {
    pub fn is_configured(&self) -> bool {
        match self {
            Self::ApiKey { key } => !key.is_empty(),
            Self::OAuth { access, .. } => !access.is_empty(),
            Self::NoAuth => true,
        }
    }

    pub fn is_supported_for_provider(&self, provider: &str) -> bool {
        matches!(
            (provider, self),
            (crate::providers::OPENAI_CODEX_PROVIDER, Self::OAuth { .. })
        )
    }
}

fn is_auth_ready_for_provider(provider: &str, credential: &ProviderCredential) -> bool {
    credential.is_configured() && credential.is_supported_for_provider(provider)
}

#[derive(Clone, PartialEq, Eq)]
pub enum AuthState {
    Ready {
        provider: String,
        credential: ProviderCredential,
    },
    Missing {
        provider: String,
    },
}

impl fmt::Debug for AuthState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Ready {
                provider,
                credential,
            } => f
                .debug_struct("Ready")
                .field("provider", provider)
                .field("credential", credential)
                .finish(),
            Self::Missing { provider } => f
                .debug_struct("Missing")
                .field("provider", provider)
                .finish(),
        }
    }
}

impl AuthState {
    pub fn for_provider(provider: impl Into<String>, auth: Option<&ProviderCredential>) -> Self {
        Self::for_provider_with_custom(provider, auth, &BTreeMap::new())
    }

    pub fn for_provider_with_custom(
        provider: impl Into<String>,
        auth: Option<&ProviderCredential>,
        custom_providers: &BTreeMap<String, CustomProviderConfig>,
    ) -> Self {
        let provider = provider.into();
        match auth {
            Some(credential)
                if (is_auth_ready_for_provider(&provider, credential)
                    || (custom_providers.contains_key(&provider)
                        && matches!(
                            credential,
                            ProviderCredential::ApiKey { .. } | ProviderCredential::NoAuth
                        )
                        && credential.is_configured())) =>
            {
                Self::Ready {
                    provider,
                    credential: credential.clone(),
                }
            }
            _ => Self::Missing { provider },
        }
    }

    pub fn is_ready(&self) -> bool {
        matches!(self, Self::Ready { .. })
    }

    pub fn provider(&self) -> &str {
        match self {
            Self::Ready { provider, .. } | Self::Missing { provider } => provider,
        }
    }

    pub fn credential(&self) -> Option<&ProviderCredential> {
        match self {
            Self::Ready { credential, .. } => Some(credential),
            Self::Missing { .. } => None,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CliConfigOverrides {
    pub provider: Option<String>,
    pub model: Option<String>,
    pub api_key: Option<String>,
}

#[derive(Clone, PartialEq, Eq)]
pub struct EffectiveConfig {
    pub provider: Option<String>,
    pub model: Option<String>,
    pub no_color: bool,
    pub file_autocomplete_respects_gitignore: bool,
    pub custom_providers: BTreeMap<String, CustomProviderConfig>,
    pub thinking_level: ThinkingLevel,
    /// Deprecated compatibility surface. Present only when resolved auth is an API key.
    pub api_key: Option<String>,
    pub auth: Option<ProviderCredential>,
    pub paths: McPaths,
}

impl fmt::Debug for EffectiveConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EffectiveConfig")
            .field("provider", &self.provider)
            .field("model", &self.model)
            .field("no_color", &self.no_color)
            .field(
                "file_autocomplete_respects_gitignore",
                &self.file_autocomplete_respects_gitignore,
            )
            .field("custom_providers", &self.custom_providers)
            .field("api_key", &self.api_key.as_ref().map(|_| "<redacted>"))
            .field("auth", &self.auth)
            .field("thinking_level", &self.thinking_level)
            .field("paths", &self.paths)
            .finish()
    }
}

impl EffectiveConfig {
    pub fn load(paths: McPaths, cli: CliConfigOverrides) -> anyhow::Result<Self> {
        let settings = read_settings(&paths)?;
        validate_custom_provider_settings(&settings)?;
        let auth_file = read_auth(&paths)?;

        let no_color = resolve_no_color(&settings);
        let provider = cli
            .provider
            .or_else(|| env::var("MC_PROVIDER").ok())
            .or(settings.provider);
        let model = cli
            .model
            .or_else(|| env::var("MC_MODEL").ok())
            .or(settings.model);
        let provider_id = provider
            .as_deref()
            .unwrap_or(crate::providers::OPENAI_CODEX_PROVIDER);
        let auth = resolve_provider_credential(
            provider_id,
            &auth_file,
            cli.api_key,
            &settings.custom_providers,
        )?;
        let api_key = match &auth {
            Some(ProviderCredential::ApiKey { key }) => Some(key.clone()),
            _ => None,
        };

        Ok(Self {
            provider,
            model,
            no_color,
            file_autocomplete_respects_gitignore: settings.file_autocomplete_respects_gitignore,
            custom_providers: settings.custom_providers,
            thinking_level: settings.thinking_level.unwrap_or_default(),
            api_key,
            auth,
            paths,
        })
    }

    pub fn validate_provider_ready(&self) -> Result<(), ConfigError> {
        if self.provider.as_deref().unwrap_or_default().is_empty() {
            return Err(ConfigError::MissingProvider);
        }
        if self.model.as_deref().unwrap_or_default().is_empty() {
            return Err(ConfigError::MissingModel);
        }
        self.require_auth()?;
        Ok(())
    }

    pub fn auth_state(&self) -> AuthState {
        AuthState::for_provider_with_custom(
            self.provider_id(),
            self.auth.as_ref(),
            &self.custom_providers,
        )
    }

    pub fn require_auth(&self) -> Result<ProviderCredential, ConfigError> {
        self.auth_state()
            .credential()
            .cloned()
            .ok_or_else(|| missing_auth_error(self.provider_id()))
    }

    pub fn provider_id(&self) -> &str {
        self.provider
            .as_deref()
            .unwrap_or(crate::providers::OPENAI_CODEX_PROVIDER)
    }
}

pub fn load_effective_provider_selection(
    paths: McPaths,
    provider: &str,
    model: &str,
) -> anyhow::Result<EffectiveConfig> {
    let settings = read_settings(&paths)?;
    validate_custom_provider_settings(&settings)?;
    let auth_file = read_auth(&paths)?;
    let auth = resolve_provider_credential(provider, &auth_file, None, &settings.custom_providers)?;
    let api_key = match &auth {
        Some(ProviderCredential::ApiKey { key }) => Some(key.clone()),
        _ => None,
    };
    Ok(EffectiveConfig {
        provider: Some(provider.to_string()),
        model: Some(model.to_string()),
        no_color: resolve_no_color(&settings),
        file_autocomplete_respects_gitignore: settings.file_autocomplete_respects_gitignore,
        custom_providers: settings.custom_providers,
        thinking_level: settings.thinking_level.unwrap_or_default(),
        api_key,
        auth,
        paths,
    })
}

impl ConfigError {
    pub(crate) fn missing_auth(provider: &str) -> Self {
        missing_auth_error(provider)
    }
}

fn missing_auth_error(provider: &str) -> ConfigError {
    let custom = McPaths::resolve()
        .ok()
        .and_then(|paths| read_settings(&paths).ok())
        .and_then(|settings| settings.custom_providers.get(provider).cloned());
    let message = if let Some(custom) = custom {
        match custom.api_key_env_var {
            Some(env_var) => format!("missing auth: custom provider '{provider}' is configured but environment variable {env_var} is missing or empty"),
            None => format!("missing auth: custom provider '{provider}' is configured for no-auth but could not be prepared"),
        }
    } else if provider == crate::providers::OPENAI_CODEX_PROVIDER {
        "missing auth: missing OAuth auth for provider 'openai-codex'; run /login openai-codex; --api-key, MC_API_KEY, and OPENAI_API_KEY are unsupported for openai-codex; OAuth auth includes access token and accountId in ~/.mc/auth.json".to_string()
    } else {
        format!("missing auth for provider '{provider}'; configure provider-keyed auth in ~/.mc/auth.json")
    };
    ConfigError::MissingAuth {
        provider: provider.to_string(),
        message,
    }
}

fn resolve_no_color(settings: &Settings) -> bool {
    env::var_os("NO_COLOR").is_some() || settings.no_color.unwrap_or(false)
}

pub fn resolve_provider_credential(
    provider: &str,
    auth: &Auth,
    cli_api_key: Option<String>,
    custom_providers: &BTreeMap<String, CustomProviderConfig>,
) -> anyhow::Result<Option<ProviderCredential>> {
    if let Some(custom) = custom_providers.get(provider) {
        return Ok(match &custom.api_key_env_var {
            Some(env_var) => env::var(env_var)
                .ok()
                .filter(|key| !key.is_empty())
                .map(|key| ProviderCredential::ApiKey { key }),
            None => Some(ProviderCredential::NoAuth),
        });
    }
    if provider != crate::providers::OPENAI_CODEX_PROVIDER {
        if let Some(key) = cli_api_key.filter(|key| !key.is_empty()) {
            return Ok(Some(ProviderCredential::ApiKey { key }));
        }
        if let Ok(key) = env::var("MC_API_KEY") {
            if !key.is_empty() {
                return Ok(Some(ProviderCredential::ApiKey { key }));
            }
        }
    }
    if provider == "openai" {
        return Ok(None);
    }
    if let Some(record) = auth.providers.get(provider) {
        return Ok(Some(match record {
            AuthProviderRecord::ApiKey { key } => ProviderCredential::ApiKey { key: key.clone() },
            AuthProviderRecord::OAuth {
                access, account_id, ..
            } => ProviderCredential::OAuth {
                access: access.clone(),
                account_id: account_id.clone(),
            },
        }));
    }
    Ok(None)
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ConfigError {
    #[error("missing provider; set --provider, MC_PROVIDER, or provider in ~/.mc/settings.json")]
    MissingProvider,
    #[error("missing model; set --model, MC_MODEL, or model in ~/.mc/settings.json")]
    MissingModel,
    #[error("{message}")]
    MissingAuth { provider: String, message: String },
}

pub fn is_custom_provider_id(provider: &str, settings: &Settings) -> bool {
    settings.custom_providers.contains_key(provider)
}

pub fn custom_provider(
    paths: &McPaths,
    provider: &str,
) -> anyhow::Result<Option<CustomProviderConfig>> {
    let settings = read_settings(paths)?;
    validate_custom_provider_settings(&settings)?;
    Ok(settings.custom_providers.get(provider).cloned())
}

fn deserialize_optional_env_var<'de, D>(deserializer: D) -> Result<Option<String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = Option::<String>::deserialize(deserializer)?;
    Ok(value.and_then(|value| {
        let trimmed = value.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        }
    }))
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

fn normalized_disabled_skill_names(settings: &Settings) -> BTreeSet<String> {
    settings
        .disabled_skills
        .iter()
        .map(|name| name.trim())
        .filter(|name| !name.is_empty())
        .map(ToString::to_string)
        .collect()
}

pub fn disabled_skill_names(paths: &McPaths) -> anyhow::Result<BTreeSet<String>> {
    Ok(normalized_disabled_skill_names(&read_settings(paths)?))
}

pub fn selected_primary_agent(paths: &McPaths) -> anyhow::Result<Option<String>> {
    Ok(read_settings(paths)?.selected_primary_agent)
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
        effective = normalized_disabled_skill_names(settings);
        if disabled {
            effective.insert(skill_name.to_string());
        } else {
            effective.remove(skill_name);
        }
        settings.disabled_skills = effective.iter().cloned().collect();
    })?;
    Ok(effective)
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
    let hooks = serde_json::to_value(&settings.hooks)?;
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
    if settings.hooks.is_default() {
        object.remove("hooks");
    } else {
        object.insert("hooks".to_string(), hooks);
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

pub fn read_auth(paths: &McPaths) -> anyhow::Result<Auth> {
    validate_auth_file_before_read(&paths.auth_file)?;
    read_json_if_exists(&paths.auth_file).map(|auth| auth.unwrap_or_default())
}

fn validate_auth_file_before_read(path: &Path) -> anyhow::Result<()> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error.into()),
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.file_type().is_symlink() {
            anyhow::bail!(
                "auth.json must be a regular private file; symlinked auth files are not allowed"
            );
        }
        if metadata.permissions().mode() & 0o077 != 0 {
            anyhow::bail!("auth.json permissions must be private/owner-only (0600 or stricter)");
        }
    }
    #[cfg(not(unix))]
    {
        let _ = metadata;
    }
    Ok(())
}

pub fn write_auth(paths: &McPaths, auth: &Auth) -> anyhow::Result<()> {
    fs::create_dir_all(&paths.root)?;
    atomic_write_with_permissions(
        &paths.auth_file,
        serde_json::to_string_pretty(auth)?.as_bytes(),
        Some(0o600),
    )?;
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogoutAuthRemoval {
    pub provider_id: String,
    pub removed: bool,
    pub auth: Auth,
}

pub fn remove_provider_auth(
    paths: &McPaths,
    provider_id: &str,
) -> anyhow::Result<LogoutAuthRemoval> {
    let mut auth = read_auth(paths)?;
    let removed = auth.providers.remove(provider_id).is_some();
    if removed {
        write_auth(paths, &auth)?;
    }
    Ok(LogoutAuthRemoval {
        provider_id: provider_id.to_string(),
        removed,
        auth,
    })
}

pub fn clear_provider_auth(config: &EffectiveConfig) -> anyhow::Result<Auth> {
    let provider = config.provider_id();
    if provider == crate::providers::OPENAI_CODEX_PROVIDER {
        return Ok(remove_provider_auth(&config.paths, provider)?.auth);
    }
    Ok(remove_provider_auth(&config.paths, provider)?.auth)
}

pub fn load_context_budget(
    config: &EffectiveConfig,
) -> anyhow::Result<crate::context::ContextBudget> {
    Ok(read_settings(&config.paths)?.context.unwrap_or_default())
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
    use std::sync::Mutex;
    use tempfile::TempDir;

    static ENV_LOCK: Mutex<()> = Mutex::new(());

    struct EnvSnapshot(Vec<(&'static str, Option<std::ffi::OsString>)>);

    impl Drop for EnvSnapshot {
        fn drop(&mut self) {
            for (key, value) in &self.0 {
                match value {
                    Some(value) => env::set_var(key, value),
                    None => env::remove_var(key),
                }
            }
        }
    }

    fn isolate_env() -> EnvSnapshot {
        let keys = [
            "MC_PROVIDER",
            "MC_MODEL",
            "MC_API_KEY",
            "OPENAI_API_KEY",
            "MC_HOME",
            "NO_COLOR",
            "CUSTOM_PROVIDER_API_KEY",
            "OTHER_PROVIDER_API_KEY",
        ];
        let snapshot = EnvSnapshot(keys.map(|key| (key, env::var_os(key))).into());
        for key in keys {
            env::remove_var(key);
        }
        snapshot
    }

    fn write_auth_fixture(path: &Path, text: &str) {
        fs::write(path, text).unwrap();
        #[cfg(unix)]
        set_mode(path, 0o600);
    }

    #[cfg(unix)]
    fn set_mode(path: &Path, mode: u32) {
        use std::os::unix::fs::PermissionsExt;
        let mut permissions = fs::metadata(path).unwrap().permissions();
        permissions.set_mode(mode);
        fs::set_permissions(path, permissions).unwrap();
    }

    #[test]
    fn session_title_settings_require_enabled_and_explicit_provider_model() {
        let absent: Settings = serde_json::from_str("{}").unwrap();
        assert_eq!(absent.session_titles.eligible_config().unwrap(), None);

        let disabled: Settings = serde_json::from_str(
            r#"{"session_titles":{"enabled":false,"provider":"title-provider","model":"title-model"}}"#,
        )
        .unwrap();
        assert_eq!(
            disabled.session_titles.provider.as_deref(),
            Some("title-provider")
        );
        assert_eq!(
            disabled.session_titles.model.as_deref(),
            Some("title-model")
        );
        assert_eq!(disabled.session_titles.eligible_config().unwrap(), None);

        let enabled: Settings = serde_json::from_str(
            r#"{"session_titles":{"enabled":true,"provider":" title-provider ","model":" title-model "}}"#,
        )
        .unwrap();
        assert_eq!(
            enabled.session_titles.eligible_config().unwrap(),
            Some(SessionTitleConfig {
                provider: "title-provider".to_string(),
                model: "title-model".to_string(),
            })
        );

        let missing_provider: Settings =
            serde_json::from_str(r#"{"session_titles":{"enabled":true,"model":"title-model"}}"#)
                .unwrap();
        assert!(missing_provider
            .session_titles
            .eligible_config()
            .unwrap_err()
            .contains("provider"));

        let blank_model: Settings = serde_json::from_str(
            r#"{"session_titles":{"enabled":true,"provider":"title-provider","model":"  "}}"#,
        )
        .unwrap();
        assert!(blank_model
            .session_titles
            .eligible_config()
            .unwrap_err()
            .contains("model"));
    }

    #[test]
    fn title_provider_selection_uses_explicit_settings_without_assistant_fallback() {
        let _lock = ENV_LOCK.lock().unwrap();
        let _env = isolate_env();
        let temp = TempDir::new().unwrap();
        let paths = McPaths::from_root(temp.path().join("mc"));
        upsert_custom_provider(
            &paths,
            "title-provider",
            make_custom_provider_config("Title Provider", "http://localhost:8080/v1", "").unwrap(),
        )
        .unwrap();
        update_settings_preserving_unknown_top_level_fields(&paths, |settings| {
            settings.provider = Some("assistant-provider".to_string());
            settings.model = Some("assistant-model".to_string());
            settings.session_titles = SessionTitleSettings {
                enabled: true,
                provider: Some("title-provider".to_string()),
                model: Some("title-model".to_string()),
            };
        })
        .unwrap();
        env::set_var("MC_PROVIDER", "env-provider");
        env::set_var("MC_MODEL", "env-model");

        let title = read_settings(&paths)
            .unwrap()
            .session_titles
            .eligible_config()
            .unwrap()
            .unwrap();
        let config =
            load_effective_provider_selection(paths, &title.provider, &title.model).unwrap();

        assert_eq!(config.provider.as_deref(), Some("title-provider"));
        assert_eq!(config.model.as_deref(), Some("title-model"));
        assert!(matches!(config.auth, Some(ProviderCredential::NoAuth)));
    }

    #[test]
    fn hook_settings_defaults_are_inert_redacted_and_warn() {
        let settings: Settings = serde_json::from_str("{}").unwrap();
        assert!(!settings.hooks.enabled);
        assert_eq!(settings.hooks.payload, HookPayloadMode::Redacted);
        assert_eq!(settings.hooks.failure_policy, HookFailurePolicy::Warn);
        assert!(settings.hooks.before_tool.is_empty());
        assert!(settings.hooks.after_tool.is_empty());
    }

    #[test]
    fn hook_settings_parse_policies_payloads_filters_and_bounds() {
        let settings: Settings = serde_json::from_str(
            r#"{
                "hooks": {
                    "enabled": true,
                    "payload": "full",
                    "timeout_seconds": 10,
                    "stdout_max_bytes": 1024,
                    "stderr_max_bytes": 2048,
                    "failure_policy": "ignore",
                    "before_tool": [
                        {"label":"gate","command":"printf ok","failure_policy":"block","include_tools":["write"],"exclude_tools":["read"]}
                    ],
                    "after_tool": [
                        {"label":"audit","command":"printf ok","payload":"redacted","failure_policy":"fail"}
                    ]
                }
            }"#,
        )
        .unwrap();
        assert!(settings.hooks.enabled);
        assert_eq!(settings.hooks.payload, HookPayloadMode::Full);
        assert_eq!(settings.hooks.failure_policy, HookFailurePolicy::Ignore);
        assert_eq!(
            settings.hooks.before_tool[0].failure_policy,
            Some(HookFailurePolicy::Block)
        );
        assert!(settings.hooks.before_tool[0].matches_tool("write"));
        assert!(!settings.hooks.before_tool[0].matches_tool("read"));
        assert_eq!(
            settings.hooks.after_tool[0].payload,
            Some(HookPayloadMode::Redacted)
        );
        assert_eq!(
            settings.hooks.after_tool[0].failure_policy,
            Some(HookFailurePolicy::Fail)
        );
    }

    #[test]
    fn hook_settings_reject_after_block_and_invalid_limits() {
        let after_block = serde_json::from_str::<Settings>(
            r#"{"hooks":{"enabled":true,"after_tool":[{"command":"printf no","failure_policy":"block"}]}}"#,
        )
        .unwrap_err()
        .to_string();
        assert!(after_block.contains("block"), "{after_block}");

        let timeout = serde_json::from_str::<Settings>(r#"{"hooks":{"timeout_seconds":0}}"#)
            .unwrap_err()
            .to_string();
        assert!(timeout.contains("timeout_seconds"), "{timeout}");

        let limit = serde_json::from_str::<Settings>(r#"{"hooks":{"stdout_max_bytes":0}}"#)
            .unwrap_err()
            .to_string();
        assert!(limit.contains("stdout_max_bytes"), "{limit}");
    }

    #[test]
    fn hook_settings_preserve_unknown_fields_on_settings_update() {
        let temp = TempDir::new().unwrap();
        let paths = McPaths::from_root(temp.path().join("mc"));
        fs::create_dir_all(&paths.root).unwrap();
        fs::write(
            &paths.settings_file,
            r#"{"future_setting":true,"hooks":{"enabled":true,"before_tool":[{"label":"audit","command":"printf ok"}]}}"#,
        )
        .unwrap();

        set_selected_primary_agent(&paths, Some("tars_1")).unwrap();
        let value: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&paths.settings_file).unwrap()).unwrap();
        assert_eq!(value["future_setting"], true);
        assert_eq!(value["hooks"]["enabled"], true);
        assert_eq!(value["hooks"]["before_tool"][0]["label"], "audit");
        assert_eq!(value["selected_primary_agent"], "tars_1");
    }

    #[test]
    fn hook_settings_reject_after_block_after_global_override_resolution() {
        let inherited_block = serde_json::from_str::<Settings>(
            r#"{"hooks":{"enabled":true,"failure_policy":"block","after_tool":[{"command":"printf no"}]}}"#,
        )
        .unwrap_err()
        .to_string();
        assert!(inherited_block.contains("block"), "{inherited_block}");

        let explicit_override: Settings = serde_json::from_str(
            r#"{"hooks":{"enabled":true,"failure_policy":"block","after_tool":[{"command":"printf ok","failure_policy":"warn"}]}}"#,
        )
        .unwrap();
        assert_eq!(
            explicit_override.hooks.after_tool[0].failure_policy,
            Some(HookFailurePolicy::Warn)
        );
    }

    #[test]
    fn thinking_level_settings_default_valid_invalid_and_persistence() {
        let absent: Settings = serde_json::from_str("{}").unwrap();
        assert_eq!(absent.thinking_level, None);

        let valid: Settings = serde_json::from_str(r#"{"thinking_level":"high"}"#).unwrap();
        assert_eq!(valid.thinking_level, Some(ThinkingLevel::High));
        assert!(serde_json::to_string(&valid)
            .unwrap()
            .contains("thinking_level"));

        let error = serde_json::from_str::<Settings>(r#"{"thinking_level":"maximum"}"#)
            .unwrap_err()
            .to_string();
        assert!(error.contains("expected one of"), "{error}");

        let temp = TempDir::new().unwrap();
        let paths = McPaths::from_root(temp.path().join("mc"));
        fs::create_dir_all(&paths.root).unwrap();
        fs::write(
            &paths.settings_file,
            r#"{"provider":"openai-codex","future_setting":{"keep":true},"auth":{"access":"do-not-copy"}}"#,
        )
        .unwrap();

        set_thinking_level(&paths, ThinkingLevel::Medium).unwrap();
        let value: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&paths.settings_file).unwrap()).unwrap();
        assert_eq!(value["thinking_level"], "medium");
        assert_eq!(value["future_setting"]["keep"], true);
        assert_eq!(value["auth"]["access"], "do-not-copy");
        assert!(!value.to_string().contains("sk-secret"));

        let config = EffectiveConfig::load(paths, CliConfigOverrides::default()).unwrap();
        assert_eq!(config.thinking_level, ThinkingLevel::Medium);
    }

    #[test]
    fn selected_primary_agent_settings_default_null_and_valid_serde() {
        let absent: Settings = serde_json::from_str("{}").unwrap();
        assert_eq!(absent.selected_primary_agent, None);
        let null: Settings = serde_json::from_str(r#"{"selected_primary_agent":null}"#).unwrap();
        assert_eq!(null.selected_primary_agent, None);
        let valid: Settings =
            serde_json::from_str(r#"{"selected_primary_agent":"orchestrator"}"#).unwrap();
        assert_eq!(
            valid.selected_primary_agent.as_deref(),
            Some("orchestrator")
        );
        let serialized = serde_json::to_string(&valid).unwrap();
        assert!(serialized.contains("selected_primary_agent"));
        assert!(serialized.contains("orchestrator"));
    }

    #[test]
    fn selected_primary_agent_persistence_preserves_unknown_fields_and_stores_only_id_or_null() {
        let temp = TempDir::new().unwrap();
        let paths = McPaths::from_root(temp.path().join("mc"));
        fs::create_dir_all(&paths.root).unwrap();
        fs::write(
            &paths.settings_file,
            r#"{"provider":"openai-codex","future_setting":{"keep":true},"auth":{"accountId":"do-not-copy"}}"#,
        )
        .unwrap();

        set_selected_primary_agent(&paths, Some("tars_1")).unwrap();
        let value: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&paths.settings_file).unwrap()).unwrap();
        assert_eq!(value["future_setting"]["keep"], true);
        assert_eq!(value["provider"], "openai-codex");
        assert_eq!(value["selected_primary_agent"], "tars_1");
        assert!(!value.to_string().contains("profile body"));
        assert!(!value.to_string().contains("sk-secret"));

        set_selected_primary_agent(&paths, None).unwrap();
        let value: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&paths.settings_file).unwrap()).unwrap();
        assert_eq!(value["selected_primary_agent"], serde_json::Value::Null);
        assert_eq!(value["future_setting"]["keep"], true);
    }

    #[test]
    fn selected_primary_agent_persistence_rejects_invalid_ids() {
        let temp = TempDir::new().unwrap();
        let paths = McPaths::from_root(temp.path().join("mc"));
        let error = set_selected_primary_agent(&paths, Some("bad/id")).unwrap_err();
        assert!(error.to_string().contains("primary agent id"), "{error}");
        assert!(!paths.settings_file.exists());
    }

    #[test]
    fn custom_provider_base_url_normalizes_api_root_and_rejects_endpoint_urls() {
        assert_eq!(
            normalize_custom_provider_base_url("https://example.test/v1/").unwrap(),
            "https://example.test/v1"
        );
        assert_eq!(
            normalize_custom_provider_base_url("http://localhost:11434/v1").unwrap(),
            "http://localhost:11434/v1"
        );
        assert!(normalize_custom_provider_base_url("https://example.test/v1/responses").is_err());
        assert!(normalize_custom_provider_base_url("http://example.test/v1").is_err());
        let userinfo_error =
            normalize_custom_provider_base_url("https://user:password@example.test/v1")
                .unwrap_err()
                .to_string();
        assert!(userinfo_error.contains("userinfo"), "{userinfo_error}");
        assert!(!userinfo_error.contains("password"), "{userinfo_error}");
        assert!(
            normalize_custom_provider_base_url("https://example.test/v1?api_key=secret").is_err()
        );
    }

    #[test]
    fn persisted_custom_provider_base_url_rejects_userinfo_without_leaking_secret() {
        let temp = TempDir::new().unwrap();
        let paths = McPaths::from_root(temp.path().join("mc"));
        fs::create_dir_all(&paths.root).unwrap();
        fs::write(
            &paths.settings_file,
            r#"{"custom_providers":{"bad":{"label":"Bad","base_url":"https://user:password@example.test/v1","api_key_env_var":"CUSTOM_PROVIDER_API_KEY"}}}"#,
        )
        .unwrap();
        write_auth_fixture(&paths.auth_file, "{}");

        let error = EffectiveConfig::load(
            paths,
            CliConfigOverrides {
                provider: Some("bad".to_string()),
                model: Some("model".to_string()),
                ..CliConfigOverrides::default()
            },
        )
        .unwrap_err()
        .to_string();

        assert!(error.contains("custom provider 'bad'"), "{error}");
        assert!(error.contains("userinfo"), "{error}");
        assert!(!error.contains("password"), "{error}");
    }

    #[test]
    fn custom_provider_id_derives_from_label_and_rejects_reserved() {
        assert_eq!(
            derive_custom_provider_id("Local Llama").unwrap(),
            "local-llama"
        );
        assert_eq!(
            derive_custom_provider_id("  My__Provider!! 1 ").unwrap(),
            "my-provider-1"
        );
        assert!(derive_custom_provider_id("!!!").is_err());
        assert_eq!(derive_custom_provider_id("openai").unwrap(), "openai");
        assert!(derive_custom_provider_id("openai codex").is_err());
    }

    #[test]
    fn optional_env_var_validation_allows_blank_and_rejects_secret_like_values() {
        assert_eq!(validate_optional_env_var_name("   ").unwrap(), None);
        assert_eq!(
            validate_optional_env_var_name(" LOCAL_PROVIDER_API_KEY ")
                .unwrap()
                .as_deref(),
            Some("LOCAL_PROVIDER_API_KEY")
        );
        assert!(validate_optional_env_var_name("sk-secret-looking").is_err());
        assert!(validate_optional_env_var_name("lowercase").is_err());
    }

    #[test]
    fn custom_provider_optional_auth_serde_compatibility() {
        let env_backed: Settings = serde_json::from_str(
            r#"{"custom_providers":{"local":{"label":"Local","base_url":"http://localhost:8080/v1","api_key_env_var":"LOCAL_API_KEY"}}}"#,
        )
        .unwrap();
        assert_eq!(
            env_backed.custom_providers["local"]
                .api_key_env_var
                .as_deref(),
            Some("LOCAL_API_KEY")
        );
        let no_auth: Settings = serde_json::from_str(
            r#"{"custom_providers":{"local":{"label":"Local","base_url":"http://localhost:8080/v1"}}}"#,
        )
        .unwrap();
        assert_eq!(no_auth.custom_providers["local"].api_key_env_var, None);
        let whitespace: Settings = serde_json::from_str(
            r#"{"custom_providers":{"local":{"label":"Local","base_url":"http://localhost:8080/v1","api_key_env_var":"   "}}}"#,
        )
        .unwrap();
        assert_eq!(whitespace.custom_providers["local"].api_key_env_var, None);
        let serialized = serde_json::to_string(&no_auth).unwrap();
        assert!(!serialized.contains("api_key_env_var"));
    }

    #[test]
    fn no_auth_custom_provider_resolves_ready_without_global_fallback() {
        let _lock = ENV_LOCK.lock().unwrap();
        let _env = isolate_env();
        let temp = TempDir::new().unwrap();
        let paths = McPaths::from_root(temp.path().join("mc"));
        upsert_custom_provider(
            &paths,
            "local-provider",
            make_custom_provider_config("Local", "http://localhost:8080/v1", "").unwrap(),
        )
        .unwrap();
        env::set_var("OPENAI_API_KEY", "ignored-openai");
        env::set_var("MC_API_KEY", "ignored-mc");
        let config = EffectiveConfig::load(
            paths,
            CliConfigOverrides {
                provider: Some("local-provider".into()),
                model: Some("model-a".into()),
                api_key: Some("ignored-cli".into()),
            },
        )
        .unwrap();
        assert!(matches!(config.auth, Some(ProviderCredential::NoAuth)));
        assert!(config.auth_state().is_ready());
        assert_eq!(config.api_key, None);
    }

    #[test]
    fn custom_provider_serialized_schema_has_no_dead_catalog_path() {
        let temp = TempDir::new().unwrap();
        let paths = McPaths::from_root(temp.path().join("mc"));
        let cfg = make_custom_provider_config(
            "Local",
            "https://provider.test/v1/",
            "CUSTOM_PROVIDER_API_KEY",
        )
        .unwrap();
        upsert_custom_provider(&paths, "local-provider", cfg).unwrap();
        let text = fs::read_to_string(&paths.settings_file).unwrap();
        assert!(text.contains("custom_providers"));
        assert!(text.contains("base_url"));
        assert!(text.contains("api_key_env_var"));
        assert!(!text.contains("catalog_path"));
    }

    #[test]
    fn custom_provider_update_preserves_unknown_top_level_settings_fields() {
        let temp = TempDir::new().unwrap();
        let paths = McPaths::from_root(temp.path().join("mc"));
        fs::create_dir_all(&paths.root).unwrap();
        fs::write(
            &paths.settings_file,
            r#"{"provider":"openai-codex","future_setting":{"keep":true}}"#,
        )
        .unwrap();
        let cfg = make_custom_provider_config(
            "Local",
            "https://provider.test/v1",
            "CUSTOM_PROVIDER_API_KEY",
        )
        .unwrap();
        upsert_custom_provider(&paths, "local-provider", cfg).unwrap();
        let value: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&paths.settings_file).unwrap()).unwrap();
        assert_eq!(value["future_setting"]["keep"], true);
        assert_eq!(value["provider"], "openai-codex");
        assert_eq!(
            value["custom_providers"]["local-provider"]["label"],
            "Local"
        );
    }

    #[test]
    fn custom_provider_auth_reads_named_env_only() {
        let _lock = ENV_LOCK.lock().unwrap();
        let _env = isolate_env();
        let temp = TempDir::new().unwrap();
        let paths = McPaths::from_root(temp.path().join("mc"));
        let cfg = make_custom_provider_config(
            "Local",
            "https://provider.test/v1",
            "CUSTOM_PROVIDER_API_KEY",
        )
        .unwrap();
        upsert_custom_provider(&paths, "local-provider", cfg).unwrap();
        env::set_var("OPENAI_API_KEY", "ignored-openai");
        env::set_var("MC_API_KEY", "ignored-mc");
        let config = EffectiveConfig::load(
            paths.clone(),
            CliConfigOverrides {
                provider: Some("local-provider".into()),
                model: Some("model-a".into()),
                api_key: Some("ignored-cli".into()),
            },
        )
        .unwrap();
        assert!(config.auth.is_none());
        env::set_var("CUSTOM_PROVIDER_API_KEY", "custom-key");
        let config = EffectiveConfig::load(
            paths,
            CliConfigOverrides {
                provider: Some("local-provider".into()),
                model: Some("model-a".into()),
                api_key: Some("ignored-cli".into()),
            },
        )
        .unwrap();
        assert_eq!(config.api_key.as_deref(), Some("custom-key"));
    }

    #[test]
    fn read_auth_missing_file_returns_default() {
        let temp = TempDir::new().unwrap();
        let paths = McPaths::from_root(temp.path().join("mc"));
        assert_eq!(read_auth(&paths).unwrap(), Auth::default());
    }

    #[cfg(unix)]
    #[test]
    fn read_auth_rejects_group_or_world_accessible_file_on_unix() {
        let temp = TempDir::new().unwrap();
        let paths = McPaths::from_root(temp.path().join("mc"));
        fs::create_dir_all(&paths.root).unwrap();
        fs::write(&paths.auth_file, r#"{"api_key":"secret"}"#).unwrap();
        set_mode(&paths.auth_file, 0o644);

        let error = read_auth(&paths).unwrap_err().to_string();
        assert!(error.contains("auth.json"), "{error}");
        assert!(error.contains("private/owner-only"), "{error}");
    }

    #[cfg(unix)]
    #[test]
    fn read_auth_rejects_insecure_invalid_json_before_parse_on_unix() {
        let temp = TempDir::new().unwrap();
        let paths = McPaths::from_root(temp.path().join("mc"));
        fs::create_dir_all(&paths.root).unwrap();
        fs::write(&paths.auth_file, "not json").unwrap();
        set_mode(&paths.auth_file, 0o664);

        let error = read_auth(&paths).unwrap_err().to_string();
        assert!(error.contains("private/owner-only"), "{error}");
        assert!(!error.contains("expected"), "{error}");
    }

    #[cfg(unix)]
    #[test]
    fn read_auth_rejects_symlink_on_unix() {
        use std::os::unix::fs::symlink;

        let temp = TempDir::new().unwrap();
        let paths = McPaths::from_root(temp.path().join("mc"));
        fs::create_dir_all(&paths.root).unwrap();
        let target = temp.path().join("target-auth.json");
        fs::write(&target, r#"{"api_key":"secret"}"#).unwrap();
        set_mode(&target, 0o600);
        symlink(&target, &paths.auth_file).unwrap();

        let error = read_auth(&paths).unwrap_err().to_string();
        assert!(error.contains("auth.json"), "{error}");
        assert!(error.contains("symlink"), "{error}");
    }

    #[cfg(unix)]
    #[test]
    fn write_auth_uses_private_permissions_on_unix() {
        use std::os::unix::fs::PermissionsExt;

        let temp = TempDir::new().unwrap();
        let paths = McPaths::from_root(temp.path().join("mc"));
        write_auth(&paths, &Auth::default()).unwrap();
        let mode = fs::metadata(&paths.auth_file).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }

    #[test]
    fn remove_provider_auth_removes_only_selected_provider() {
        let temp = TempDir::new().unwrap();
        let paths = McPaths::from_root(temp.path().join("mc"));
        fs::create_dir_all(&paths.root).unwrap();
        write_auth_fixture(
            &paths.auth_file,
            r#"{
  "api_key":"legacy-key",
  "openai-codex":{"type":"oauth","access":"codex-access","refresh":"codex-refresh","accountId":"acct"},
  "other":{"type":"api_key","key":"other-key"}
}"#,
        );

        let removal =
            remove_provider_auth(&paths, crate::providers::OPENAI_CODEX_PROVIDER).unwrap();
        let saved = read_auth(&paths).unwrap();

        assert!(removal.removed);
        assert!(!saved
            .providers
            .contains_key(crate::providers::OPENAI_CODEX_PROVIDER));
        assert!(saved.providers.contains_key("other"));
        assert_eq!(saved.api_key.as_deref(), Some("legacy-key"));
    }

    #[test]
    fn remove_provider_auth_missing_provider_is_noop_without_write() {
        let temp = TempDir::new().unwrap();
        let paths = McPaths::from_root(temp.path().join("mc"));
        fs::create_dir_all(&paths.root).unwrap();
        write_auth_fixture(&paths.auth_file, r#"{"api_key":"legacy-key"}"#);
        let before = fs::metadata(&paths.auth_file).unwrap().modified().unwrap();

        let removal =
            remove_provider_auth(&paths, crate::providers::OPENAI_CODEX_PROVIDER).unwrap();
        let after = fs::metadata(&paths.auth_file).unwrap().modified().unwrap();

        assert!(!removal.removed);
        assert_eq!(before, after);
        assert_eq!(
            read_auth(&paths).unwrap().api_key.as_deref(),
            Some("legacy-key")
        );
    }

    #[test]
    fn remove_provider_auth_respects_mc_home_paths() {
        let temp = TempDir::new().unwrap();
        let paths = McPaths::from_root(temp.path().join("custom-mc-home"));
        fs::create_dir_all(&paths.root).unwrap();
        write_auth_fixture(
            &paths.auth_file,
            r#"{"openai-codex":{"type":"oauth","access":"codex-access","accountId":"acct"}}"#,
        );

        remove_provider_auth(&paths, crate::providers::OPENAI_CODEX_PROVIDER).unwrap();

        assert!(paths.auth_file.exists());
        assert!(!read_auth(&paths)
            .unwrap()
            .providers
            .contains_key(crate::providers::OPENAI_CODEX_PROVIDER));
    }

    #[test]
    fn remove_provider_auth_malformed_auth_fails_without_write() {
        let temp = TempDir::new().unwrap();
        let paths = McPaths::from_root(temp.path().join("mc"));
        fs::create_dir_all(&paths.root).unwrap();
        write_auth_fixture(&paths.auth_file, "not json");

        let error = remove_provider_auth(&paths, crate::providers::OPENAI_CODEX_PROVIDER)
            .unwrap_err()
            .to_string();

        assert!(
            error.contains("expected") || error.contains("key"),
            "{error}"
        );
        assert_eq!(fs::read_to_string(&paths.auth_file).unwrap(), "not json");
    }

    #[cfg(unix)]
    #[test]
    fn remove_provider_auth_unsafe_auth_file_fails_without_mutation() {
        let temp = TempDir::new().unwrap();
        let paths = McPaths::from_root(temp.path().join("mc"));
        fs::create_dir_all(&paths.root).unwrap();
        let original =
            r#"{"openai-codex":{"type":"oauth","access":"codex-access","accountId":"acct"}}"#;
        fs::write(&paths.auth_file, original).unwrap();
        set_mode(&paths.auth_file, 0o644);

        let error = remove_provider_auth(&paths, crate::providers::OPENAI_CODEX_PROVIDER)
            .unwrap_err()
            .to_string();

        assert!(error.contains("private/owner-only"), "{error}");
        assert_eq!(fs::read_to_string(&paths.auth_file).unwrap(), original);
    }

    #[test]
    fn config_precedence_cli_over_env_over_files() {
        let _lock = ENV_LOCK.lock().unwrap();
        let _env = isolate_env();
        let temp = TempDir::new().unwrap();
        let paths = McPaths::from_root(temp.path().join("mc"));
        fs::create_dir_all(&paths.root).unwrap();
        fs::write(
            &paths.settings_file,
            r#"{"provider":"file-provider","model":"file-model"}"#,
        )
        .unwrap();
        write_auth_fixture(&paths.auth_file, r#"{"api_key":"file-key"}"#);

        env::set_var("MC_PROVIDER", "env-provider");
        env::set_var("MC_MODEL", "env-model");
        env::set_var("MC_API_KEY", "env-key");

        let config = EffectiveConfig::load(
            paths,
            CliConfigOverrides {
                provider: Some("cli-provider".to_string()),
                model: Some("cli-model".to_string()),
                api_key: Some("cli-key".to_string()),
            },
        )
        .unwrap();

        assert_eq!(config.provider.as_deref(), Some("cli-provider"));
        assert_eq!(config.model.as_deref(), Some("cli-model"));
        assert_eq!(config.api_key.as_deref(), Some("cli-key"));

        env::remove_var("MC_PROVIDER");
        env::remove_var("MC_MODEL");
        env::remove_var("MC_API_KEY");
    }

    #[test]
    fn config_precedence_env_over_files() {
        let _lock = ENV_LOCK.lock().unwrap();
        let _env = isolate_env();
        let temp = TempDir::new().unwrap();
        let paths = McPaths::from_root(temp.path().join("mc"));
        fs::create_dir_all(&paths.root).unwrap();
        fs::write(
            &paths.settings_file,
            r#"{"provider":"file-provider","model":"file-model"}"#,
        )
        .unwrap();
        write_auth_fixture(&paths.auth_file, r#"{"api_key":"file-key"}"#);

        env::set_var("MC_PROVIDER", "env-provider");
        env::set_var("MC_MODEL", "env-model");
        env::set_var("MC_API_KEY", "env-key");

        let config = EffectiveConfig::load(paths, CliConfigOverrides::default()).unwrap();
        assert_eq!(config.provider.as_deref(), Some("env-provider"));
        assert_eq!(config.model.as_deref(), Some("env-model"));
        assert_eq!(config.api_key.as_deref(), Some("env-key"));

        env::remove_var("MC_PROVIDER");
        env::remove_var("MC_MODEL");
        env::remove_var("MC_API_KEY");
    }

    #[test]
    fn file_autocomplete_respects_gitignore_defaults_true() {
        let settings: Settings = serde_json::from_str("{}").unwrap();

        assert!(settings.file_autocomplete_respects_gitignore);
    }

    #[test]
    fn file_autocomplete_respects_gitignore_explicit_false_parses() {
        let settings: Settings =
            serde_json::from_str(r#"{"file_autocomplete_respects_gitignore":false}"#).unwrap();

        assert!(!settings.file_autocomplete_respects_gitignore);
    }

    #[test]
    fn file_autocomplete_respects_gitignore_effective_config_preserves_setting() {
        let _lock = ENV_LOCK.lock().unwrap();
        let _env = isolate_env();
        let temp = TempDir::new().unwrap();
        let paths = McPaths::from_root(temp.path().join("mc"));
        fs::create_dir_all(&paths.root).unwrap();
        fs::write(
            &paths.settings_file,
            r#"{"file_autocomplete_respects_gitignore":false}"#,
        )
        .unwrap();

        let config = EffectiveConfig::load(paths, CliConfigOverrides::default()).unwrap();

        assert!(!config.file_autocomplete_respects_gitignore);
    }

    #[test]
    fn file_autocomplete_respects_gitignore_provider_selection_preserves_setting() {
        let _lock = ENV_LOCK.lock().unwrap();
        let _env = isolate_env();
        let temp = TempDir::new().unwrap();
        let paths = McPaths::from_root(temp.path().join("mc"));
        fs::create_dir_all(&paths.root).unwrap();
        fs::write(
            &paths.settings_file,
            r#"{"file_autocomplete_respects_gitignore":false}"#,
        )
        .unwrap();

        let config = load_effective_provider_selection(paths, "openai", "gpt-test").unwrap();

        assert!(!config.file_autocomplete_respects_gitignore);
    }

    #[test]
    fn settings_no_color_applies_when_env_is_absent() {
        let _lock = ENV_LOCK.lock().unwrap();
        let _env = isolate_env();
        let temp = TempDir::new().unwrap();
        let paths = McPaths::from_root(temp.path().join("mc"));
        fs::create_dir_all(&paths.root).unwrap();
        fs::write(&paths.settings_file, r#"{"no_color":true}"#).unwrap();

        let config = EffectiveConfig::load(paths, CliConfigOverrides::default()).unwrap();

        assert!(config.no_color);
    }

    #[test]
    fn no_color_env_presence_overrides_settings_false() {
        let _lock = ENV_LOCK.lock().unwrap();
        let _env = isolate_env();
        let temp = TempDir::new().unwrap();
        let paths = McPaths::from_root(temp.path().join("mc"));
        fs::create_dir_all(&paths.root).unwrap();
        fs::write(&paths.settings_file, r#"{"no_color":false}"#).unwrap();
        env::set_var("NO_COLOR", "");

        let config = EffectiveConfig::load(paths, CliConfigOverrides::default()).unwrap();

        assert!(config.no_color);
        env::remove_var("NO_COLOR");
    }

    #[test]
    fn credential_like_settings_fields_are_ignored_for_auth() {
        let _lock = ENV_LOCK.lock().unwrap();
        let _env = isolate_env();
        let temp = TempDir::new().unwrap();
        let paths = McPaths::from_root(temp.path().join("mc"));
        fs::create_dir_all(&paths.root).unwrap();
        fs::write(
            &paths.settings_file,
            r#"{
            "provider":"openai",
            "model":"file-model",
            "api_key":"settings-should-not-win",
            "openai_api_key":"settings-should-not-win",
            "access":"settings-should-not-win",
            "refresh":"settings-should-not-win",
            "accountId":"settings-should-not-win",
            "openai":{"type":"api_key","key":"settings-should-not-win"},
            "openai-codex":{"type":"oauth","access":"settings-should-not-win","accountId":"settings-should-not-win"}
        }"#,
        )
        .unwrap();

        let config = EffectiveConfig::load(paths, CliConfigOverrides::default()).unwrap();

        assert_eq!(config.provider.as_deref(), Some("openai"));
        assert!(config.auth.is_none());
        assert!(config.api_key.is_none());
    }

    #[test]
    fn mc_home_selects_runtime_root_before_settings_are_read() {
        let _lock = ENV_LOCK.lock().unwrap();
        let _env = isolate_env();
        let temp = TempDir::new().unwrap();
        let env_root = temp.path().join("env-root");
        fs::create_dir_all(&env_root).unwrap();
        fs::write(env_root.join("settings.json"), r#"{"mc_home":"ignored"}"#).unwrap();
        env::set_var("MC_HOME", &env_root);

        let paths = McPaths::resolve().unwrap();

        assert_eq!(paths.root, env_root);
        assert_eq!(paths.prompts, env_root.join("prompts"));
        env::remove_var("MC_HOME");
    }

    #[test]
    fn mc_paths_from_root_includes_prompt_override_directory() {
        let root = PathBuf::from("/tmp/mc-test-root");
        let paths = McPaths::from_root(root.clone());

        assert_eq!(paths.prompts, root.join("prompts"));
        assert_eq!(paths.subagents, root.join("subagents"));
    }

    #[test]
    fn openai_env_and_legacy_api_keys_do_not_create_builtin_auth() {
        let _lock = ENV_LOCK.lock().unwrap();
        let _env = isolate_env();
        let temp = TempDir::new().unwrap();
        let paths = McPaths::from_root(temp.path().join("mc"));
        fs::create_dir_all(&paths.root).unwrap();
        write_auth_fixture(
            &paths.auth_file,
            r#"{"api_key":"legacy-key","openai":{"type":"api_key","key":"provider-key"}}"#,
        );
        env::set_var("OPENAI_API_KEY", "env-openai-key");

        let config = EffectiveConfig::load(
            paths,
            CliConfigOverrides {
                provider: Some("openai".to_string()),
                ..CliConfigOverrides::default()
            },
        )
        .unwrap();

        assert!(config.auth_state().credential().is_none());
        assert!(config.api_key.is_none());
        env::remove_var("OPENAI_API_KEY");
    }

    #[test]
    fn legacy_flat_api_key_is_openai_compatibility_only() {
        let _lock = ENV_LOCK.lock().unwrap();
        let _env = isolate_env();
        let temp = TempDir::new().unwrap();
        let paths = McPaths::from_root(temp.path().join("mc"));
        fs::create_dir_all(&paths.root).unwrap();
        write_auth_fixture(&paths.auth_file, r#"{"api_key":"legacy-key"}"#);

        let openai = EffectiveConfig::load(
            paths.clone(),
            CliConfigOverrides {
                provider: Some("openai".to_string()),
                ..CliConfigOverrides::default()
            },
        )
        .unwrap();
        let codex = EffectiveConfig::load(
            paths,
            CliConfigOverrides {
                provider: Some("openai-codex".to_string()),
                ..CliConfigOverrides::default()
            },
        )
        .unwrap();

        assert!(openai.auth_state().credential().is_none());
        assert!(openai.api_key.is_none());
        assert!(codex.auth.is_none());
    }

    #[test]
    fn openai_codex_resolves_oauth_and_ignores_openai_api_key_env() {
        let _lock = ENV_LOCK.lock().unwrap();
        let _env = isolate_env();
        let temp = TempDir::new().unwrap();
        let paths = McPaths::from_root(temp.path().join("mc"));
        fs::create_dir_all(&paths.root).unwrap();
        write_auth_fixture(
            &paths.auth_file,
            r#"{"openai-codex":{"type":"oauth","access":"codex-access","refresh":"refresh","expires":123,"accountId":"acct"}}"#,
        );
        env::set_var("OPENAI_API_KEY", "must-not-use");

        let config = EffectiveConfig::load(
            paths,
            CliConfigOverrides {
                provider: Some("openai-codex".to_string()),
                ..CliConfigOverrides::default()
            },
        )
        .unwrap();

        assert_eq!(
            config.auth,
            Some(ProviderCredential::OAuth {
                access: "codex-access".to_string(),
                account_id: Some("acct".to_string())
            })
        );
        assert!(config.api_key.is_none());
        env::remove_var("OPENAI_API_KEY");
    }

    #[test]
    fn codex_api_key_is_not_auth_ready() {
        let state = AuthState::for_provider(
            crate::providers::OPENAI_CODEX_PROVIDER,
            Some(&ProviderCredential::ApiKey {
                key: "not-for-codex".to_string(),
            }),
        );

        assert_eq!(
            state,
            AuthState::Missing {
                provider: crate::providers::OPENAI_CODEX_PROVIDER.to_string()
            }
        );
    }

    #[test]
    fn codex_oauth_is_auth_ready() {
        assert!(AuthState::for_provider(
            crate::providers::OPENAI_CODEX_PROVIDER,
            Some(&ProviderCredential::OAuth {
                access: "codex-access".to_string(),
                account_id: Some("acct".to_string()),
            }),
        )
        .is_ready());
    }

    #[test]
    fn unknown_provider_missing_auth_message_is_actionable() {
        let error = ConfigError::missing_auth("openai").to_string();
        assert!(error.contains("missing auth for provider 'openai'"));
        assert!(error.contains("configure"));
    }

    #[test]
    fn codex_missing_oauth_message_is_actionable() {
        let error = ConfigError::missing_auth(crate::providers::OPENAI_CODEX_PROVIDER).to_string();
        assert!(error.contains("missing OAuth auth"));
        assert!(error.contains("accountId"));
    }

    #[test]
    fn codex_rejects_cli_api_key_with_actionable_diagnostic() {
        let _lock = ENV_LOCK.lock().unwrap();
        let _env = isolate_env();
        let temp = TempDir::new().unwrap();
        let paths = McPaths::from_root(temp.path().join("mc"));
        fs::create_dir_all(&paths.root).unwrap();

        let config = EffectiveConfig::load(
            paths,
            CliConfigOverrides {
                provider: Some(crate::providers::OPENAI_CODEX_PROVIDER.to_string()),
                model: Some(crate::providers::DEFAULT_CODEX_MODEL.to_string()),
                api_key: Some("sk-cli-secret".to_string()),
            },
        )
        .unwrap();
        let error = config.require_auth().unwrap_err().to_string();

        assert!(!config.auth_state().is_ready());
        assert!(error.contains("--api-key"));
        assert!(error.contains("unsupported for openai-codex"));
        assert!(error.contains("OAuth"));
        assert!(!error.contains("sk-cli-secret"));
    }

    #[test]
    fn credential_debug_output_is_redacted() {
        let auth = Auth {
            api_key: Some("sk-flat-secret".to_string()),
            providers: BTreeMap::from([
                (
                    "openai".to_string(),
                    AuthProviderRecord::ApiKey {
                        key: "sk-provider-secret".to_string(),
                    },
                ),
                (
                    "openai-codex".to_string(),
                    AuthProviderRecord::OAuth {
                        access: "access-secret".to_string(),
                        refresh: Some("refresh-secret".to_string()),
                        expires: Some(123),
                        account_id: Some("acct-secret".to_string()),
                    },
                ),
            ]),
        };
        let temp = TempDir::new().unwrap();
        let config = EffectiveConfig {
            provider: Some("openai-codex".to_string()),
            model: Some("model".to_string()),
            no_color: false,
            file_autocomplete_respects_gitignore: true,
            custom_providers: std::collections::BTreeMap::new(),
            thinking_level: crate::thinking::ThinkingLevel::Default,
            api_key: Some("sk-effective-secret".to_string()),
            auth: Some(ProviderCredential::OAuth {
                access: "effective-access-secret".to_string(),
                account_id: Some("effective-acct-secret".to_string()),
            }),
            paths: McPaths::from_root(temp.path().join("mc")),
        };
        let debug = format!(
            "{auth:?} {:?} {:?} {config:?}",
            config.auth.as_ref().unwrap(),
            AuthState::for_provider(
                crate::providers::OPENAI_CODEX_PROVIDER,
                config.auth.as_ref()
            )
        );

        for secret in [
            "sk-flat-secret",
            "sk-provider-secret",
            "access-secret",
            "refresh-secret",
            "acct-secret",
            "sk-effective-secret",
            "effective-access-secret",
            "effective-acct-secret",
        ] {
            assert!(!debug.contains(secret), "debug leaked {secret}: {debug}");
        }
        assert!(debug.contains("<redacted>"));
    }

    #[test]
    fn codex_rejects_api_key_as_ready_auth() {
        assert!(!AuthState::for_provider(
            crate::providers::OPENAI_CODEX_PROVIDER,
            Some(&ProviderCredential::ApiKey {
                key: "sk-test".to_string(),
            }),
        )
        .is_ready());
    }

    #[test]
    fn openai_oauth_is_not_auth_ready() {
        let state = AuthState::for_provider(
            "openai",
            Some(&ProviderCredential::OAuth {
                access: "codex-access".to_string(),
                account_id: Some("acct".to_string()),
            }),
        );

        assert_eq!(
            state,
            AuthState::Missing {
                provider: "openai".to_string()
            }
        );
    }

    #[test]
    fn disabled_skill_settings_default_and_preserve_unknown_fields() {
        let temp = TempDir::new().unwrap();
        let paths = McPaths::from_root(temp.path().join("mc"));
        fs::create_dir_all(&paths.root).unwrap();
        fs::write(
            &paths.settings_file,
            r#"{"future_setting":true,"disabled_skills":[" review ","","plan","review"],"provider":"openai"}"#,
        )
        .unwrap();

        let disabled = disabled_skill_names(&paths).unwrap();
        assert_eq!(
            disabled,
            BTreeSet::from(["plan".to_string(), "review".to_string()])
        );

        let disabled = set_skill_disabled(&paths, "lint", true).unwrap();
        assert!(disabled.contains("lint"));
        let disabled = set_skill_disabled(&paths, "plan", false).unwrap();
        assert!(!disabled.contains("plan"));
        assert!(disabled.contains("review"));

        let raw = fs::read_to_string(&paths.settings_file).unwrap();
        assert!(raw.contains("future_setting"));
        assert!(raw.contains("review"));
        assert!(raw.contains("lint"));
        assert!(!raw.contains("api_key"));
        assert!(!raw.contains("accountId"));
        assert_eq!(paths.auth_file, paths.root.join("auth.json"));
        assert!(!paths.auth_file.exists());
    }

    #[test]
    fn disabled_skill_settings_empty_list_omitted() {
        let temp = TempDir::new().unwrap();
        let paths = McPaths::from_root(temp.path().join("mc"));
        assert!(disabled_skill_names(&paths).unwrap().is_empty());
        set_skill_disabled(&paths, "review", true).unwrap();
        set_skill_disabled(&paths, "review", false).unwrap();
        let raw = fs::read_to_string(&paths.settings_file).unwrap();
        assert!(!raw.contains("disabled_skills"));
    }
}
