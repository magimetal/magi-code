use crate::persistence::{atomic_write, atomic_write_with_permissions};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    env, fs,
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

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Settings {
    pub provider: Option<String>,
    pub model: Option<String>,
    pub no_color: Option<bool>,
    pub context: Option<crate::context::ContextBudget>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Auth {
    #[serde(default)]
    pub api_key: Option<String>,
    #[serde(flatten)]
    pub providers: BTreeMap<String, AuthProviderRecord>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProviderCredential {
    ApiKey {
        key: String,
    },
    OAuth {
        access: String,
        account_id: Option<String>,
    },
}

impl ProviderCredential {
    pub fn is_configured(&self) -> bool {
        match self {
            Self::ApiKey { key } => !key.is_empty(),
            Self::OAuth { access, .. } => !access.is_empty(),
        }
    }

    pub fn is_supported_for_provider(&self, provider: &str) -> bool {
        matches!(
            (provider, self),
            (crate::providers::OPENAI_PROVIDER, Self::ApiKey { .. })
                | (crate::providers::OPENAI_CODEX_PROVIDER, Self::OAuth { .. })
        )
    }
}

fn is_auth_ready_for_provider(provider: &str, credential: &ProviderCredential) -> bool {
    credential.is_configured() && credential.is_supported_for_provider(provider)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuthState {
    Ready {
        provider: String,
        credential: ProviderCredential,
    },
    Missing {
        provider: String,
    },
}

impl AuthState {
    pub fn for_provider(provider: impl Into<String>, auth: Option<&ProviderCredential>) -> Self {
        let provider = provider.into();
        match auth {
            Some(credential) if is_auth_ready_for_provider(&provider, credential) => Self::Ready {
                provider,
                credential: credential.clone(),
            },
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EffectiveConfig {
    pub provider: Option<String>,
    pub model: Option<String>,
    pub no_color: bool,
    /// Deprecated compatibility surface. Present only when resolved auth is an API key.
    pub api_key: Option<String>,
    pub auth: Option<ProviderCredential>,
    pub paths: McPaths,
}

impl EffectiveConfig {
    pub fn load(paths: McPaths, cli: CliConfigOverrides) -> anyhow::Result<Self> {
        let settings = read_settings(&paths)?;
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
        let auth = resolve_provider_credential(provider_id, &auth_file, cli.api_key)?;
        let api_key = match &auth {
            Some(ProviderCredential::ApiKey { key }) => Some(key.clone()),
            _ => None,
        };

        Ok(Self {
            provider,
            model,
            no_color,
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
        AuthState::for_provider(self.provider_id(), self.auth.as_ref())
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

impl ConfigError {
    pub(crate) fn missing_auth(provider: &str) -> Self {
        missing_auth_error(provider)
    }
}

fn missing_auth_error(provider: &str) -> ConfigError {
    let message = if provider == crate::providers::OPENAI_PROVIDER {
        "missing auth: missing API key for provider 'openai'; set --api-key, MC_API_KEY, OPENAI_API_KEY, or provider-keyed api_key auth in ~/.mc/auth.json".to_string()
    } else if provider == crate::providers::OPENAI_CODEX_PROVIDER {
        "missing auth: missing OAuth auth for provider 'openai-codex'; import provider-keyed OAuth auth with access token and accountId in ~/.mc/auth.json".to_string()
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
) -> anyhow::Result<Option<ProviderCredential>> {
    if let Some(key) = cli_api_key.filter(|key| !key.is_empty()) {
        return Ok(Some(ProviderCredential::ApiKey { key }));
    }
    if let Ok(key) = env::var("MC_API_KEY") {
        if !key.is_empty() {
            return Ok(Some(ProviderCredential::ApiKey { key }));
        }
    }
    if provider == crate::providers::OPENAI_PROVIDER {
        if let Ok(key) = env::var("OPENAI_API_KEY") {
            if !key.is_empty() {
                return Ok(Some(ProviderCredential::ApiKey { key }));
            }
        }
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
    if provider == crate::providers::OPENAI_PROVIDER {
        if let Some(key) = auth.api_key.clone().filter(|key| !key.is_empty()) {
            return Ok(Some(ProviderCredential::ApiKey { key }));
        }
    }
    Ok(None)
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ConfigError {
    #[error("missing provider; set --provider, MC_PROVIDER, or provider in ~/.mc/settings.json")]
    MissingProvider,
    #[error("missing model; set --model, MC_MODEL, or model in ~/.mc/settings.json")]
    MissingModel,
    #[error(
        "missing API key for provider 'openai'; set --api-key, MC_API_KEY, OPENAI_API_KEY, or provider-keyed api_key auth in ~/.mc/auth.json"
    )]
    MissingApiKey,
    #[error("{message}")]
    MissingAuth { provider: String, message: String },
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
    read_json_if_exists(&paths.auth_file).map(|auth| auth.unwrap_or_default())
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

pub fn write_provider_api_key(config: &EffectiveConfig, api_key: &str) -> anyhow::Result<Auth> {
    let provider = config.provider_id();
    if provider != crate::providers::OPENAI_PROVIDER {
        anyhow::bail!(
            "/login <api-key> is supported only for provider 'openai'; import provider-keyed OAuth auth for 'openai-codex'"
        );
    }
    let mut auth = read_auth(&config.paths)?;
    auth.providers.insert(
        provider.to_string(),
        AuthProviderRecord::ApiKey {
            key: api_key.to_string(),
        },
    );
    auth.api_key = None;
    write_auth(&config.paths, &auth)?;
    Ok(auth)
}

pub fn clear_provider_auth(config: &EffectiveConfig) -> anyhow::Result<Auth> {
    let provider = config.provider_id();
    let mut auth = read_auth(&config.paths)?;
    auth.providers.remove(provider);
    if provider == crate::providers::OPENAI_PROVIDER {
        auth.api_key = None;
    }
    write_auth(&config.paths, &auth)?;
    Ok(auth)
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
    fn codex_oauth_and_openai_api_key_are_auth_ready() {
        assert!(AuthState::for_provider(
            crate::providers::OPENAI_CODEX_PROVIDER,
            Some(&ProviderCredential::OAuth {
                access: "codex-access".to_string(),
                account_id: Some("acct".to_string()),
            }),
        )
        .is_ready());

        assert!(AuthState::for_provider(
            crate::providers::OPENAI_PROVIDER,
            Some(&ProviderCredential::ApiKey {
                key: "openai-key".to_string(),
            }),
        )
        .is_ready());
    }

    #[test]
    fn openai_missing_api_key_message_is_actionable() {
        let error = ConfigError::missing_auth(crate::providers::OPENAI_PROVIDER).to_string();
        assert!(error.contains("missing API key"));
        assert!(error.contains("OPENAI_API_KEY"));
    }

    #[test]
    fn codex_missing_oauth_message_is_actionable() {
        let error = ConfigError::missing_auth(crate::providers::OPENAI_CODEX_PROVIDER).to_string();
        assert!(error.contains("missing OAuth auth"));
        assert!(error.contains("accountId"));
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
            crate::providers::OPENAI_PROVIDER,
            Some(&ProviderCredential::OAuth {
                access: "codex-access".to_string(),
                account_id: Some("acct".to_string()),
            }),
        );

        assert_eq!(
            state,
            AuthState::Missing {
                provider: crate::providers::OPENAI_PROVIDER.to_string()
            }
        );
    }
}
