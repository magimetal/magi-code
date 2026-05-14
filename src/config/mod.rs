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
    /// Deprecated compatibility surface. Present only when resolved auth is an API key.
    pub api_key: Option<String>,
    pub auth: Option<ProviderCredential>,
    pub paths: McPaths,
}

impl EffectiveConfig {
    pub fn load(paths: McPaths, cli: CliConfigOverrides) -> anyhow::Result<Self> {
        let settings: Settings = read_json_if_exists(&paths.settings_file)?.unwrap_or_default();
        let auth_file: Auth = read_json_if_exists(&paths.auth_file)?.unwrap_or_default();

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
        if self.auth.as_ref().is_none_or(|auth| !auth.is_configured()) {
            return Err(ConfigError::MissingAuth {
                provider: self.provider.clone().unwrap_or_default(),
            });
        }
        Ok(())
    }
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
        "missing API key; set --api-key, MC_API_KEY, OPENAI_API_KEY, or api_key in ~/.mc/auth.json"
    )]
    MissingApiKey,
    #[error("missing auth for provider '{provider}'; set --api-key/MC_API_KEY for runtime override, provider-keyed ~/.mc/auth.json, or OPENAI_API_KEY only for provider 'openai'")]
    MissingAuth { provider: String },
}

fn read_json_if_exists<T: for<'de> Deserialize<'de>>(path: &Path) -> anyhow::Result<Option<T>> {
    if !path.exists() {
        return Ok(None);
    }
    let text = fs::read_to_string(path)?;
    Ok(Some(serde_json::from_str(&text)?))
}
