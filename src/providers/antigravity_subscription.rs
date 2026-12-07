//! Google Antigravity CLI (`agy`) discovery, readiness and model catalog.
//! Turns run natively in `agy acp`; see `crate::agent::native_acp`.
use crate::{
    cancellation::AgentCancellation,
    model_catalog::ModelCatalogEntry,
    tools::process::{BoundedChildProcessLimits, run_bounded_child_process},
};
use std::{
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::Mutex,
    time::{Duration, Instant},
};

// One probe result serves provider checks, readiness and catalog loads in this window.
// Failures are cached for a shorter window so repeated checks do not each wait for `agy`,
// while a fresh sign-in is still noticed within seconds.
const CLI_STATUS_SUCCESS_CACHE_TTL: Duration = Duration::from_secs(5);
const CLI_STATUS_FAILURE_CACHE_TTL: Duration = Duration::from_secs(2);
const AGY_SIGN_IN_GUIDANCE: &str = "run `agy` once and complete Google sign-in";
/// API-key and Vertex settings that would switch `agy` away from subscription billing.
const NON_SUBSCRIPTION_CREDENTIAL_ENV: [&str; 6] = [
    "GEMINI_API_KEY",
    "GOOGLE_API_KEY",
    "GOOGLE_GENAI_USE_VERTEXAI",
    "GOOGLE_CLOUD_PROJECT",
    "GOOGLE_CLOUD_LOCATION",
    "GOOGLE_APPLICATION_CREDENTIALS",
];

type CliStatus = Result<Vec<ModelCatalogEntry>, String>;

static CLI_STATUS_CACHE: Mutex<Option<(Instant, CliStatus)>> = Mutex::new(None);

pub(crate) fn cli_subscription_ready() -> bool {
    probe_cli_subscription().is_ok()
}

/// Models available to the signed-in Antigravity account, cached briefly.
pub(crate) fn probe_cli_subscription() -> CliStatus {
    let cached = CLI_STATUS_CACHE
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .as_ref()
        .filter(|(probed_at, status)| {
            let ttl = if status.is_ok() {
                CLI_STATUS_SUCCESS_CACHE_TTL
            } else {
                CLI_STATUS_FAILURE_CACHE_TTL
            };
            probed_at.elapsed() < ttl
        })
        .map(|(_, status)| status.clone());
    if let Some(status) = cached {
        return status;
    }
    let status = list_cli_models();
    *CLI_STATUS_CACHE.lock().unwrap_or_else(|p| p.into_inner()) =
        Some((Instant::now(), status.clone()));
    status
}

/// Keeps API-key and Vertex billing out of every `agy` child process.
pub(crate) fn remove_non_subscription_credentials(command: &mut Command) {
    for key in NON_SUBSCRIPTION_CREDENTIAL_ENV {
        command.env_remove(key);
    }
}

fn is_executable_file(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path)
            .is_ok_and(|metadata| metadata.is_file() && metadata.permissions().mode() & 0o111 != 0)
    }
    #[cfg(not(unix))]
    {
        path.is_file()
    }
}

/// `agy` from `PATH`, else installer default `~/.local/bin/agy`.
pub(crate) fn agy_cli_program() -> PathBuf {
    std::env::var_os("PATH")
        .and_then(|path| {
            std::env::split_paths(&path)
                .map(|dir| dir.join("agy"))
                .find(|path| is_executable_file(path))
        })
        .or_else(|| {
            dirs::home_dir()
                .map(|home| home.join(".local/bin/agy"))
                .filter(|path| is_executable_file(path))
        })
        .and_then(|path| std::fs::canonicalize(path).ok())
        .unwrap_or_else(|| "agy".into())
}

fn list_cli_models() -> Result<Vec<ModelCatalogEntry>, String> {
    if !cfg!(unix) {
        return Err("Antigravity subscription requires Unix (macOS, Linux, or WSL)".into());
    }
    let mut command = Command::new(agy_cli_program());
    command
        .arg("models")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    remove_non_subscription_credentials(&mut command);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    let child = command.spawn().map_err(|error| {
        format!("cannot run `agy` ({error}); install Google Antigravity CLI and put `agy` on PATH")
    })?;
    let output = run_bounded_child_process(
        child,
        BoundedChildProcessLimits {
            stdout_max_bytes: 64 * 1024,
            stderr_max_bytes: 16 * 1024,
            timeout: Duration::from_secs(20),
            poll_interval: Duration::from_millis(20),
        },
        &AgentCancellation::default(),
    )
    .map_err(|error| format!("`agy models` failed: {error}"))?;
    if output.timed_out {
        return Err("`agy models` timed out".into());
    }
    if output.stdout_truncated || output.stderr_truncated {
        return Err("`agy models` output too large".into());
    }
    if let Some(warning) = output.cleanup_warning {
        return Err(format!("`agy models` {warning}"));
    }
    if !output.status.is_some_and(|status| status.success()) {
        let reason = output
            .stdout
            .lines()
            .chain(output.stderr.lines())
            .map(str::trim)
            .find(|line| line.starts_with("Error:"))
            .map(crate::output::sanitize_display_text)
            .unwrap_or_else(|| "`agy models` exited unsuccessfully".into());
        return Err(format!("{reason}; {AGY_SIGN_IN_GUIDANCE}"));
    }
    let models = parse_cli_models(&output.stdout);
    if models.is_empty() {
        return Err(format!(
            "`agy models` listed no models; {AGY_SIGN_IN_GUIDANCE}"
        ));
    }
    Ok(models)
}

/// `agy models` prints a progress line, then one `id<TAB>name` row per model.
fn parse_cli_models(stdout: &str) -> Vec<ModelCatalogEntry> {
    stdout
        .lines()
        .filter_map(|line| line.split_once('\t'))
        .filter_map(|(id, name)| {
            let id = id.trim();
            let valid = !id.is_empty()
                && id
                    .chars()
                    .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.'));
            valid.then(|| {
                let mut entry = ModelCatalogEntry::new(
                    crate::provider_ids::ANTIGRAVITY_SUBSCRIPTION_PROVIDER,
                    id,
                );
                let name = name.trim();
                if !name.is_empty() {
                    entry.display_name = Some(name.to_string());
                }
                entry
            })
        })
        .collect()
}
