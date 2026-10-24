use crate::persistence::{
    CrossProcessFileLock, atomic_write_with_permissions, in_process_file_lock,
};
use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::BTreeMap, env, fmt, fs, io::Read, path::Path};

use crate::config::{CustomProviderConfig, McPaths};
use anyhow::Context;

const OAUTH_REFRESH_SKEW_SECS: i64 = 300;
const MAX_AUTH_FILE_BYTES: usize = 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CredentialReadiness {
    Missing,
    Ready,
    Refreshable,
    Invalid,
}

impl CredentialReadiness {
    pub(crate) fn is_ready(self) -> bool {
        matches!(self, Self::Ready | Self::Refreshable)
    }
}

pub(crate) fn classify_codex_oauth_record(
    access: &str,
    refresh: Option<&str>,
    expires: Option<i64>,
    account_id: Option<&str>,
    now: i64,
) -> CredentialReadiness {
    let has_refresh_token = refresh.is_some_and(|value| !value.is_empty());
    if !access.is_empty()
        && account_id.is_some_and(|id| !id.is_empty())
        && !codex_oauth_requires_refresh(expires, now)
    {
        return CredentialReadiness::Ready;
    }
    if has_refresh_token {
        CredentialReadiness::Refreshable
    } else {
        CredentialReadiness::Invalid
    }
}

pub(crate) fn classify_provider_auth_record(
    provider: &str,
    record: Option<&AuthProviderRecord>,
    now: i64,
) -> CredentialReadiness {
    let Some(record) = record else {
        return CredentialReadiness::Missing;
    };
    match (provider, record) {
        (
            crate::provider_ids::OPENAI_CODEX_PROVIDER,
            AuthProviderRecord::OAuth {
                access,
                refresh,
                expires,
                account_id,
            },
        ) => classify_codex_oauth_record(
            access,
            refresh.as_deref(),
            *expires,
            account_id.as_deref(),
            now,
        ),
        (crate::provider_ids::ANTHROPIC_PROVIDER, AuthProviderRecord::ApiKey { key })
            if !key.is_empty() =>
        {
            CredentialReadiness::Ready
        }
        _ => CredentialReadiness::Invalid,
    }
}

pub(crate) fn custom_provider_auth_readiness(custom: &CustomProviderConfig) -> CredentialReadiness {
    match custom.api_key_env_var.as_deref() {
        Some(env_var)
            if env::var(env_var)
                .ok()
                .is_some_and(|value| !value.is_empty()) =>
        {
            CredentialReadiness::Ready
        }
        Some(_) => CredentialReadiness::Missing,
        None => CredentialReadiness::Ready,
    }
}

pub(crate) fn codex_oauth_requires_refresh(expires: Option<i64>, now: i64) -> bool {
    expires.is_none_or(|expires| expires <= now + OAUTH_REFRESH_SKEW_SECS)
}

#[derive(Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct Auth {
    #[serde(default)]
    pub(crate) api_key: Option<String>,
    #[serde(flatten)]
    pub(crate) providers: BTreeMap<String, AuthProviderRecord>,
}

impl fmt::Debug for Auth {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Auth")
            .field("api_key", &self.api_key.as_ref().map(|_| "<redacted>"))
            .field("providers", &self.providers)
            .finish()
    }
}

// Store metadata is deliberately kept out of the public Auth model. The wire shape remains
// backward-compatible with Auth while allowing refresh CAS state to survive process restarts.
#[derive(Clone, Default, PartialEq, Eq)]
pub(crate) struct AuthStore {
    auth: Auth,
    revision: u64,
    provider_generations: BTreeMap<String, u64>,
}

#[derive(Serialize, Deserialize)]
struct AuthStoreWire {
    #[serde(default)]
    api_key: Option<String>,
    #[serde(default)]
    revision: u64,
    #[serde(default)]
    provider_generations: BTreeMap<String, u64>,
    #[serde(flatten)]
    providers: BTreeMap<String, AuthProviderRecord>,
}

impl AuthStore {
    fn from_wire(wire: AuthStoreWire) -> Self {
        Self {
            auth: Auth {
                api_key: wire.api_key,
                providers: wire.providers,
            },
            revision: wire.revision,
            provider_generations: wire.provider_generations,
        }
    }

    fn to_wire(&self) -> AuthStoreWire {
        AuthStoreWire {
            api_key: self.auth.api_key.clone(),
            revision: self.revision,
            provider_generations: self.provider_generations.clone(),
            providers: self.auth.providers.clone(),
        }
    }

    pub(crate) fn auth(&self) -> &Auth {
        &self.auth
    }

    pub(crate) fn provider_generation(&self, provider_id: &str) -> u64 {
        self.provider_generations
            .get(provider_id)
            .copied()
            .unwrap_or_default()
    }
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "type")]
pub(crate) enum AuthProviderRecord {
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
pub(crate) enum ProviderCredential {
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
    pub(crate) fn readiness_for_provider(
        &self,
        provider: &str,
        custom_providers: &BTreeMap<String, CustomProviderConfig>,
    ) -> CredentialReadiness {
        match (provider, self) {
            (crate::provider_ids::OPENAI_CODEX_PROVIDER, Self::OAuth { access, account_id })
                if !access.is_empty() && account_id.as_ref().is_some_and(|id| !id.is_empty()) =>
            {
                CredentialReadiness::Ready
            }
            (crate::provider_ids::ANTHROPIC_PROVIDER, Self::ApiKey { key }) if !key.is_empty() => {
                CredentialReadiness::Ready
            }
            (crate::provider_ids::CLAUDE_SUBSCRIPTION_PROVIDER, Self::NoAuth) => {
                CredentialReadiness::Ready
            }
            (provider, Self::ApiKey { key })
                if custom_providers.contains_key(provider) && !key.is_empty() =>
            {
                CredentialReadiness::Ready
            }
            (provider, Self::NoAuth) if custom_providers.contains_key(provider) => {
                CredentialReadiness::Ready
            }
            _ => CredentialReadiness::Invalid,
        }
    }
}

// Refreshable credentials are intentionally represented only by this crate-private readiness
// result. Public callers see no credential until runtime preparation exchanges the token.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct ResolvedAuth {
    pub(crate) readiness: CredentialReadiness,
    pub(crate) credential: Option<ProviderCredential>,
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) enum AuthState {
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
    pub(crate) fn for_provider(
        provider: impl Into<String>,
        auth: Option<&ProviderCredential>,
    ) -> Self {
        Self::for_provider_with_custom(provider, auth, &BTreeMap::new())
    }

    pub(crate) fn for_provider_with_custom(
        provider: impl Into<String>,
        auth: Option<&ProviderCredential>,
        custom_providers: &BTreeMap<String, CustomProviderConfig>,
    ) -> Self {
        let provider = provider.into();
        match auth {
            Some(credential)
                if credential
                    .readiness_for_provider(&provider, custom_providers)
                    .is_ready() =>
            {
                Self::Ready {
                    provider,
                    credential: credential.clone(),
                }
            }
            _ => Self::Missing { provider },
        }
    }

    pub(crate) fn is_ready(&self) -> bool {
        matches!(self, Self::Ready { .. })
    }

    pub(crate) fn provider(&self) -> &str {
        match self {
            Self::Ready { provider, .. } | Self::Missing { provider } => provider,
        }
    }

    pub(crate) fn credential(&self) -> Option<&ProviderCredential> {
        match self {
            Self::Ready { credential, .. } => Some(credential),
            Self::Missing { .. } => None,
        }
    }
}

pub(crate) fn resolve_provider_credential(
    provider: &str,
    auth: &Auth,
    cli_api_key: Option<String>,
    custom_providers: &BTreeMap<String, CustomProviderConfig>,
) -> anyhow::Result<Option<ProviderCredential>> {
    let resolved =
        resolve_provider_credential_with_readiness(provider, auth, cli_api_key, custom_providers)?;
    if resolved.readiness == CredentialReadiness::Ready {
        Ok(resolved.credential)
    } else {
        Ok(None)
    }
}

pub(crate) fn resolve_provider_credential_with_readiness(
    provider: &str,
    auth: &Auth,
    cli_api_key: Option<String>,
    custom_providers: &BTreeMap<String, CustomProviderConfig>,
) -> anyhow::Result<ResolvedAuth> {
    if provider == crate::provider_ids::CLAUDE_SUBSCRIPTION_PROVIDER {
        let ready = cli_api_key.is_none()
            && crate::providers::claude_subscription::cli_subscription_ready();
        return Ok(ResolvedAuth {
            readiness: if ready {
                CredentialReadiness::Ready
            } else {
                CredentialReadiness::Missing
            },
            credential: ready.then_some(ProviderCredential::NoAuth),
        });
    }
    if let Some(custom) = custom_providers.get(provider) {
        let readiness = custom_provider_auth_readiness(custom);
        let credential = match readiness {
            CredentialReadiness::Ready => match &custom.api_key_env_var {
                Some(env_var) => env::var(env_var)
                    .ok()
                    .filter(|key| !key.is_empty())
                    .map(|key| ProviderCredential::ApiKey { key }),
                None => Some(ProviderCredential::NoAuth),
            },
            CredentialReadiness::Missing
            | CredentialReadiness::Invalid
            | CredentialReadiness::Refreshable => None,
        };
        return Ok(ResolvedAuth {
            readiness,
            credential,
        });
    }
    if provider == crate::provider_ids::ANTHROPIC_PROVIDER
        && let Ok(key) = env::var("ANTHROPIC_API_KEY")
        && !key.is_empty()
    {
        return Ok(ResolvedAuth {
            readiness: CredentialReadiness::Ready,
            credential: Some(ProviderCredential::ApiKey { key }),
        });
    }
    if provider != crate::provider_ids::OPENAI_CODEX_PROVIDER
        && provider != crate::provider_ids::ANTHROPIC_PROVIDER
    {
        if let Some(key) = cli_api_key.filter(|key| !key.is_empty()) {
            return Ok(ResolvedAuth {
                readiness: CredentialReadiness::Ready,
                credential: Some(ProviderCredential::ApiKey { key }),
            });
        }
        if let Ok(key) = env::var("MC_API_KEY")
            && !key.is_empty()
        {
            return Ok(ResolvedAuth {
                readiness: CredentialReadiness::Ready,
                credential: Some(ProviderCredential::ApiKey { key }),
            });
        }
    }
    if provider == "openai" {
        return Ok(ResolvedAuth {
            readiness: CredentialReadiness::Missing,
            credential: None,
        });
    }
    let Some(record) = auth.providers.get(provider) else {
        return Ok(ResolvedAuth {
            readiness: CredentialReadiness::Missing,
            credential: None,
        });
    };
    let readiness =
        classify_provider_auth_record(provider, Some(record), chrono::Utc::now().timestamp());
    let credential = match (readiness, record) {
        (CredentialReadiness::Ready, AuthProviderRecord::ApiKey { key }) => {
            Some(ProviderCredential::ApiKey { key: key.clone() })
        }
        (
            CredentialReadiness::Ready,
            AuthProviderRecord::OAuth {
                access, account_id, ..
            },
        ) => Some(ProviderCredential::OAuth {
            access: access.clone(),
            account_id: account_id.clone(),
        }),
        _ => None,
    };
    Ok(ResolvedAuth {
        readiness,
        credential,
    })
}

pub(crate) fn extract_chatgpt_account_id_from_jwt(access_token: &str) -> anyhow::Result<String> {
    let value = jwt_payload_json(access_token)?;
    standard_chatgpt_account_id_claim(&value)
        .filter(|id| !id.is_empty())
        .map(ToString::to_string)
        .ok_or_else(|| anyhow::anyhow!("Codex access token is missing ChatGPT account id claim"))
}

pub(crate) fn extract_oauth_account_id_from_jwt(access_token: &str) -> Option<String> {
    let value = jwt_payload_json(access_token).ok()?;
    standard_chatgpt_account_id_claim(&value)
        .or_else(|| value.get("chatgpt_account_id").and_then(Value::as_str))
        .or_else(|| value.get("accountId").and_then(Value::as_str))
        .filter(|id| !id.is_empty())
        .map(ToString::to_string)
}

fn jwt_payload_json(access_token: &str) -> anyhow::Result<Value> {
    let payload = access_token
        .split('.')
        .nth(1)
        .ok_or_else(|| anyhow::anyhow!("Codex access token is not a JWT"))?;
    let decoded = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(payload)?;
    Ok(serde_json::from_slice(&decoded)?)
}

fn standard_chatgpt_account_id_claim(value: &Value) -> Option<&str> {
    value
        .get("https://api.openai.com/auth.chatgpt_account_id")
        .and_then(Value::as_str)
        .or_else(|| {
            value
                .get("https://api.openai.com/auth")
                .and_then(|auth| auth.get("chatgpt_account_id"))
                .and_then(Value::as_str)
        })
}

pub(crate) fn read_auth(paths: &McPaths) -> anyhow::Result<Auth> {
    Ok(read_auth_store(paths)?.auth().clone())
}

pub(crate) fn read_auth_store(paths: &McPaths) -> anyhow::Result<AuthStore> {
    let auth_lock = auth_file_lock(&paths.auth_file)?;
    let _auth_guard = auth_lock
        .lock()
        .map_err(|_| anyhow::anyhow!("auth lock was poisoned"))?;
    let _file_guard = CrossProcessFileLock::acquire(&paths.auth_file)?;
    read_auth_store_unlocked(paths)
}

fn read_auth_store_unlocked(paths: &McPaths) -> anyhow::Result<AuthStore> {
    read_auth_file(&paths.auth_file).map(|store| store.unwrap_or_default())
}

fn read_auth_file(path: &Path) -> anyhow::Result<Option<AuthStore>> {
    validate_auth_file_path_before_open(path)?;

    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(o_no_follow());
    }
    let mut file = match options.open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        #[cfg(unix)]
        Err(error) if path_is_symlink(path) => {
            let _ = error;
            anyhow::bail!(
                "auth.json must be a regular private file; symlinked auth files are not allowed"
            );
        }
        Err(error) => {
            return Err(error).with_context(|| format!("failed to read {}", path.display()));
        }
    };
    validate_open_auth_file(&file)?;
    let file_bytes = file
        .metadata()
        .with_context(|| format!("failed to inspect {}", path.display()))?
        .len();
    if file_bytes > MAX_AUTH_FILE_BYTES as u64 {
        anyhow::bail!(
            "auth file exceeded {MAX_AUTH_FILE_BYTES} byte limit: {}",
            path.display()
        );
    }
    let mut bytes = Vec::new();
    file.by_ref()
        .take((MAX_AUTH_FILE_BYTES + 1) as u64)
        .read_to_end(&mut bytes)
        .with_context(|| format!("failed to read {}", path.display()))?;
    if bytes.len() > MAX_AUTH_FILE_BYTES {
        anyhow::bail!(
            "auth file exceeded {MAX_AUTH_FILE_BYTES} byte limit: {}",
            path.display()
        );
    }
    Ok(Some(AuthStore::from_wire(serde_json::from_slice(&bytes)?)))
}

fn validate_open_auth_file(file: &fs::File) -> anyhow::Result<()> {
    let metadata = file.metadata()?;
    if !metadata.is_file() {
        anyhow::bail!("auth.json must be a regular private file");
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o077 != 0 {
            anyhow::bail!("auth.json permissions must be private/owner-only (0600 or stricter)");
        }
    }
    Ok(())
}

#[cfg(windows)]
fn validate_auth_file_path_before_open(path: &Path) -> anyhow::Result<()> {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;

    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 => {
            anyhow::bail!(
                "auth.json must be a regular private file; reparse-point auth files are not allowed"
            );
        }
        Ok(_) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error).with_context(|| format!("failed to read {}", path.display())),
    }
}

#[cfg(not(windows))]
fn validate_auth_file_path_before_open(_path: &Path) -> anyhow::Result<()> {
    Ok(())
}

#[cfg(unix)]
fn path_is_symlink(path: &Path) -> bool {
    fs::symlink_metadata(path)
        .map(|metadata| metadata.file_type().is_symlink())
        .unwrap_or(false)
}

#[cfg(all(unix, target_os = "linux"))]
fn o_no_follow() -> i32 {
    0x20000
}

#[cfg(all(unix, not(target_os = "linux")))]
fn o_no_follow() -> i32 {
    0x100
}

fn write_auth_contents_unlocked(paths: &McPaths, store: &AuthStore) -> anyhow::Result<()> {
    fs::create_dir_all(&paths.root)?;
    atomic_write_with_permissions(
        &paths.auth_file,
        serde_json::to_string_pretty(&store.to_wire())?.as_bytes(),
        Some(0o600),
    )?;
    Ok(())
}

fn increment_store_revision(store: &mut AuthStore) -> anyhow::Result<()> {
    store.revision = store
        .revision
        .checked_add(1)
        .ok_or_else(|| anyhow::anyhow!("auth revision overflow"))?;
    Ok(())
}

fn increment_provider_generation(store: &mut AuthStore, provider_id: &str) -> anyhow::Result<()> {
    let generation = store
        .provider_generations
        .entry(provider_id.to_string())
        .or_default();
    *generation = generation
        .checked_add(1)
        .ok_or_else(|| anyhow::anyhow!("auth generation overflow for provider '{provider_id}'"))?;
    Ok(())
}

fn write_auth_mutation_unlocked(
    paths: &McPaths,
    store: &mut AuthStore,
    provider_id: &str,
) -> anyhow::Result<()> {
    // Both counters are changed before the atomic write while the caller still holds the normal
    // in-process and cross-process auth locks.
    increment_provider_generation(store, provider_id)?;
    increment_store_revision(store)?;
    write_auth_contents_unlocked(paths, store)
}

/// Mutates auth for one provider while holding the normal auth locks.
///
/// `provider_id` identifies the provider record changed by `mutate`. Its generation advances on
/// every call, even when the new record is byte-for-byte equal to the old record, preventing an
/// ABA refresh from being accepted.
pub(crate) fn update_auth(
    paths: &McPaths,
    provider_id: &str,
    mutate: impl FnOnce(&mut Auth),
) -> anyhow::Result<Auth> {
    fs::create_dir_all(&paths.root)?;
    let auth_lock = auth_file_lock(&paths.auth_file)?;
    let _auth_guard = auth_lock
        .lock()
        .map_err(|_| anyhow::anyhow!("auth lock was poisoned"))?;
    let _file_guard = CrossProcessFileLock::acquire(&paths.auth_file)?;
    let mut store = read_auth_store_unlocked(paths)?;
    let current_revision = store.revision;
    let current_generation = store.provider_generation(provider_id);
    mutate(&mut store.auth);
    // The callback is only for the record update. Do not let it rewrite either mutation counter.
    store.revision = current_revision;
    store
        .provider_generations
        .insert(provider_id.to_string(), current_generation);
    write_auth_mutation_unlocked(paths, &mut store, provider_id)?;
    Ok(store.auth.clone())
}

pub(crate) enum ConditionalAuthUpdate {
    Applied,
    Current(AuthStore),
}

/// Replaces one provider record only when the observed generation and record still match.
/// Network work must complete before acquiring these auth locks.
pub(crate) fn replace_provider_auth_if_matches(
    paths: &McPaths,
    provider_id: &str,
    expected_generation: u64,
    expected: &AuthProviderRecord,
    replacement: AuthProviderRecord,
) -> anyhow::Result<ConditionalAuthUpdate> {
    fs::create_dir_all(&paths.root)?;
    let auth_lock = auth_file_lock(&paths.auth_file)?;
    let _auth_guard = auth_lock
        .lock()
        .map_err(|_| anyhow::anyhow!("auth lock was poisoned"))?;
    let _file_guard = CrossProcessFileLock::acquire(&paths.auth_file)?;
    let mut store = read_auth_store_unlocked(paths)?;
    if store.provider_generation(provider_id) != expected_generation
        || store.auth.providers.get(provider_id) != Some(expected)
    {
        return Ok(ConditionalAuthUpdate::Current(store));
    }
    store
        .auth
        .providers
        .insert(provider_id.to_string(), replacement);
    write_auth_mutation_unlocked(paths, &mut store, provider_id)?;
    Ok(ConditionalAuthUpdate::Applied)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LogoutAuthRemoval {
    pub(crate) provider_id: String,
    pub(crate) removed: bool,
    pub(crate) auth: Auth,
}

pub(crate) fn remove_provider_auth(
    paths: &McPaths,
    provider_id: &str,
) -> anyhow::Result<LogoutAuthRemoval> {
    let auth_lock = auth_file_lock(&paths.auth_file)?;
    let _auth_guard = auth_lock
        .lock()
        .map_err(|_| anyhow::anyhow!("auth lock was poisoned"))?;
    let _file_guard = CrossProcessFileLock::acquire(&paths.auth_file)?;
    let mut store = read_auth_store_unlocked(paths)?;
    let removed = store.auth.providers.remove(provider_id).is_some();
    // Even an absent record must invalidate a pending login or refresh.
    write_auth_mutation_unlocked(paths, &mut store, provider_id)?;
    Ok(LogoutAuthRemoval {
        provider_id: provider_id.to_string(),
        removed,
        auth: store.auth,
    })
}

fn auth_file_lock(path: &Path) -> anyhow::Result<std::sync::Arc<std::sync::Mutex<()>>> {
    in_process_file_lock(path, "auth")
}
