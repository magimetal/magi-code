use super::*;
use crate::auth::*;
use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    path::{Path, PathBuf},
};
use tempfile::TempDir;

fn parse_validated_settings(raw: &str) -> anyhow::Result<Settings> {
    let settings = serde_json::from_str(raw)?;
    settings::validate_settings(&settings)?;
    Ok(settings)
}

struct EnvSnapshot {
    saved: Vec<(&'static str, Option<std::ffi::OsString>)>,
    env: crate::test_support::env::EnvGuard,
}

impl std::ops::Deref for EnvSnapshot {
    type Target = crate::test_support::env::EnvGuard;

    fn deref(&self) -> &Self::Target {
        &self.env
    }
}

impl Drop for EnvSnapshot {
    fn drop(&mut self) {
        for (key, value) in &self.saved {
            match value {
                Some(value) => self.env.set_var(key, value),
                None => self.env.remove_var(key),
            }
        }
    }
}

/// Holds the process env lock for the whole test so isolated keys cannot change mid-test.
fn isolate_env() -> EnvSnapshot {
    let keys = [
        "MC_PROVIDER",
        "MC_MODEL",
        "MC_API_KEY",
        "OPENAI_API_KEY",
        "MC_HOME",
        "NO_COLOR",
        "ANTHROPIC_API_KEY",
        "CUSTOM_PROVIDER_API_KEY",
        "OTHER_PROVIDER_API_KEY",
    ];
    let env = crate::test_support::env::env_lock();
    let saved = keys.map(|key| (key, env::var_os(key))).into();
    for key in keys {
        env.remove_var(key);
    }
    EnvSnapshot { saved, env }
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

fn fake_account_jwt(payload_json: &str) -> String {
    use base64::Engine;
    let header = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(r#"{"alg":"none"}"#);
    let payload = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(payload_json);
    format!("{header}.{payload}.")
}
mod credentials;
mod custom_providers;
mod resolution;
mod settings_values;
