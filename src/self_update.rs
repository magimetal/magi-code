#[cfg(not(windows))]
use crate::tools::process::{
    recv_pipe_reader_with_timeout, spawn_bounded_pipe_reader, terminate_child_tree_and_wait,
};
use crate::update_check::{CURRENT_VERSION, UpdateCheckResult, check_github_releases};
use anyhow::{Context, Result};
use regex::Regex;
use std::{
    env,
    ffi::OsString,
    fmt,
    io::Write,
    process::{Command, Stdio},
    sync::LazyLock,
};
#[cfg(not(windows))]
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
type ReleaseSource<'a> = dyn Fn() -> UpdateCheckResult + 'a;
type CommandRunner<'a> = dyn Fn(&InstallCommand) -> Result<CommandOutput> + 'a;

pub(crate) const AUTHENTICATED_GIT_URL: &str = "ssh://git@github.com/magimetal/magi-code.git";
const PACKAGE_NAME: &str = env!("CARGO_PKG_NAME");
const OUTPUT_LIMIT_BYTES: usize = 16 * 1024;
const DETACHED_MARKER: &str = "__magi_code_detached_update__";
#[cfg(all(not(test), not(windows)))]
const UPDATE_TIMEOUT: Duration = Duration::from_secs(600);
#[cfg(all(test, not(windows)))]
const UPDATE_TIMEOUT: Duration = Duration::from_secs(1);
#[cfg(not(windows))]
const UPDATE_POLL_INTERVAL: Duration = Duration::from_millis(20);
const GIT_SSH_COMMAND: &str = "ssh -o BatchMode=yes -o NumberOfPasswordPrompts=0 -o StrictHostKeyChecking=yes -o ConnectTimeout=2";

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct InstallCommand {
    program: String,
    args: Vec<String>,
}

impl InstallCommand {
    pub(crate) fn for_commit(commit: &str) -> Self {
        Self {
            program: "cargo".to_string(),
            args: vec![
                "install".to_string(),
                "--git".to_string(),
                AUTHENTICATED_GIT_URL.to_string(),
                "--rev".to_string(),
                commit.to_string(),
                "--locked".to_string(),
                "--force".to_string(),
                PACKAGE_NAME.to_string(),
            ],
        }
    }

    pub(crate) fn program(&self) -> &str {
        &self.program
    }

    pub(crate) fn args(&self) -> &[String] {
        &self.args
    }

    fn display(&self) -> String {
        format!("{} {}", self.program, self.args.join(" "))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CommandOutput {
    status: i32,
    stdout: String,
    stderr: String,
}

impl CommandOutput {
    pub(crate) fn new(status: i32, stdout: impl Into<String>, stderr: impl Into<String>) -> Self {
        Self {
            status,
            stdout: stdout.into(),
            stderr: stderr.into(),
        }
    }
}

pub(crate) fn run<W: Write>(writer: &mut W) -> Result<()> {
    run_with(writer, &check_github_releases, &run_cargo_install)
}

pub(crate) fn run_with<W: Write>(
    writer: &mut W,
    release_source: &ReleaseSource<'_>,
    command_runner: &CommandRunner<'_>,
) -> Result<()> {
    writeln!(writer, "Checking for latest stable magi-code release...")?;
    let update = release_source();
    let notice = match update {
        UpdateCheckResult::Available(notice) => notice,
        UpdateCheckResult::UpToDate => {
            writeln!(
                writer,
                "magi-code is already up to date (v{CURRENT_VERSION})."
            )?;
            return Ok(());
        }
        UpdateCheckResult::Failed(error) => anyhow::bail!(sanitize_updater_text(&error)),
    };

    let command = InstallCommand::for_commit(&notice.commit);
    writeln!(writer, "Updating magi-code to {}...", notice.tag)?;
    let output = match command_runner(&command) {
        Ok(output) => output,
        Err(_) => anyhow::bail!(sanitize_updater_text(format!(
            "Cannot update: failed to run `{}`. Confirm Cargo is installed and available on PATH.",
            command.display()
        ))),
    };

    if output.status == 0 && output.stdout == DETACHED_MARKER {
        writeln!(writer, "Update launched in the background.")?;
        writeln!(
            writer,
            "This command only confirms the updater started; it cannot report the final install status."
        )?;
        writeln!(
            writer,
            "magi-code must exit to release the executable lock on Windows."
        )?;
        writeln!(
            writer,
            "Run `magi-code --version` in a few minutes to confirm the update to {}.",
            notice.tag
        )?;
        return Ok(());
    }

    let stdout = truncate_output(&sanitize_updater_text(&output.stdout));
    let stderr = truncate_output(&sanitize_updater_text(&output.stderr));
    if output.status == 0 {
        writeln!(writer, "Updated magi-code to {}.", notice.tag)?;
        return Ok(());
    }

    let mut details = String::new();
    if !stderr.trim().is_empty() {
        details.push_str("\nCargo/Git error output:\n");
        details.push_str(stderr.trim());
    }
    if !stdout.trim().is_empty() {
        details.push_str("\nCargo output:\n");
        details.push_str(stdout.trim());
    }
    anyhow::bail!(sanitize_updater_text(format!(
        "Cannot update: Cargo exited with status {} for {}.\nConfirm your GitHub SSH key access for {AUTHENTICATED_GIT_URL}, then run: magi-code --update{}",
        output.status,
        command.display(),
        details
    )))
}

#[cfg(not(windows))]
fn run_cargo_install(command: &InstallCommand) -> Result<CommandOutput> {
    let mut command_process = install_process(command);
    let mut child = command_process
        .spawn()
        .with_context(|| "cargo install process failed to start")?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| anyhow::anyhow!("cargo install stdout pipe unavailable"))?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| anyhow::anyhow!("cargo install stderr pipe unavailable"))?;
    let stdout_truncated = Arc::new(AtomicBool::new(false));
    let stderr_truncated = Arc::new(AtomicBool::new(false));
    let stdout_rx =
        spawn_bounded_pipe_reader(stdout, OUTPUT_LIMIT_BYTES, Arc::clone(&stdout_truncated));
    let stderr_rx =
        spawn_bounded_pipe_reader(stderr, OUTPUT_LIMIT_BYTES, Arc::clone(&stderr_truncated));
    let started = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if started.elapsed() >= UPDATE_TIMEOUT {
            let cleanup = terminate_child_tree_and_wait(&mut child)?;
            let stdout_result = recv_pipe_reader_with_timeout(stdout_rx);
            let stderr_result = recv_pipe_reader_with_timeout(stderr_rx);
            let stdout_reader_timed_out = stdout_result.timed_out || stdout_result.join_timed_out;
            let stderr_reader_timed_out = stderr_result.timed_out || stderr_result.join_timed_out;
            let mut stderr = annotate_bounded_output(
                stderr_result.output,
                stderr_truncated.load(Ordering::Relaxed),
                stderr_reader_timed_out,
            );
            if let Some(warning) = cleanup.cleanup_warning {
                if !stderr.is_empty() {
                    stderr.push('\n');
                }
                stderr.push_str(&warning);
            }
            if !stderr.is_empty() {
                stderr.push('\n');
            }
            stderr.push_str(&format!(
                "cargo install timed out after {}s and was terminated",
                UPDATE_TIMEOUT.as_secs_f64()
            ));
            return Ok(CommandOutput::new(
                cleanup
                    .status
                    .and_then(|status| status.code())
                    .unwrap_or(124),
                annotate_bounded_output(
                    stdout_result.output,
                    stdout_truncated.load(Ordering::Relaxed),
                    stdout_reader_timed_out,
                ),
                stderr,
            ));
        }
        thread::sleep(UPDATE_POLL_INTERVAL);
    };
    let stdout_result = recv_pipe_reader_with_timeout(stdout_rx);
    let stderr_result = recv_pipe_reader_with_timeout(stderr_rx);
    let stdout_reader_timed_out = stdout_result.timed_out || stdout_result.join_timed_out;
    let stderr_reader_timed_out = stderr_result.timed_out || stderr_result.join_timed_out;
    Ok(CommandOutput::new(
        status.code().unwrap_or(1),
        annotate_bounded_output(
            stdout_result.output,
            stdout_truncated.load(Ordering::Relaxed),
            stdout_reader_timed_out,
        ),
        annotate_bounded_output(
            stderr_result.output,
            stderr_truncated.load(Ordering::Relaxed),
            stderr_reader_timed_out,
        ),
    ))
}

#[cfg(windows)]
fn run_cargo_install(command: &InstallCommand) -> Result<CommandOutput> {
    use std::os::windows::process::CommandExt;
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    let mut cmd = Command::new(command.program());
    apply_install_env_allowlist(&mut cmd);
    cmd.args(command.args())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_ASKPASS", "true")
        .env("GIT_SSH_COMMAND", GIT_SSH_COMMAND)
        .creation_flags(CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW);

    cmd.spawn()
        .with_context(|| "cargo install process failed to start")?;

    Ok(CommandOutput::new(
        0,
        DETACHED_MARKER.to_string(),
        String::new(),
    ))
}

#[cfg(not(windows))]
fn install_process(command: &InstallCommand) -> Command {
    let mut command_process = Command::new(command.program());
    apply_install_env_allowlist(&mut command_process);
    command_process
        .args(command.args())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_ASKPASS", "true")
        .env("GIT_SSH_COMMAND", GIT_SSH_COMMAND);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command_process.process_group(0);
    }
    command_process
}

fn apply_install_env_allowlist(command: &mut Command) {
    apply_install_env_allowlist_from(command, env::vars_os());
}

fn apply_install_env_allowlist_from(
    command: &mut Command,
    vars: impl IntoIterator<Item = (OsString, OsString)>,
) {
    command.env_clear();
    for (key, value) in allowed_install_env_from(vars) {
        command.env(key, value);
    }
}

fn allowed_install_env_from(
    vars: impl IntoIterator<Item = (OsString, OsString)>,
) -> Vec<(OsString, OsString)> {
    vars.into_iter()
        .filter(|(key, _)| {
            matches!(
                key.to_str(),
                Some(
                    "PATH"
                        | "HOME"
                        | "USER"
                        | "LOGNAME"
                        | "SHELL"
                        | "CARGO_HOME"
                        | "RUSTUP_HOME"
                        | "SSH_AUTH_SOCK"
                        | "TMPDIR"
                        | "LANG"
                )
            ) || key.to_str().is_some_and(|key| key.starts_with("LC_"))
        })
        .collect()
}

#[cfg(not(windows))]
fn annotate_bounded_output(mut output: String, truncated: bool, reader_timed_out: bool) -> String {
    if truncated {
        if !output.is_empty() {
            output.push('\n');
        }
        output.push_str("[output truncated while process was running]");
    }
    if reader_timed_out {
        if !output.is_empty() {
            output.push('\n');
        }
        output.push_str("[output reader timed out]");
    }
    output
}

fn truncate_output(text: &str) -> String {
    if text.len() <= OUTPUT_LIMIT_BYTES {
        return text.to_string();
    }
    let mut end = OUTPUT_LIMIT_BYTES;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    format!(
        "{}\n[output truncated after {OUTPUT_LIMIT_BYTES} bytes]",
        &text[..end]
    )
}

static UPDATER_REDACTIONS: LazyLock<Vec<(Regex, &'static str)>> = LazyLock::new(|| {
    [
        (r"https?://[^\s/@:]+:[^\s/@]+@", "https://<redacted>@"),
        (
            r"(?i)(access_token|token|api_key|code)=([^\s&]+)",
            "$1=<redacted>",
        ),
        (
            r"(?i)Authorization:\s*Bearer\s+[^\s]+",
            "Authorization: Bearer <redacted>",
        ),
        (r"(?i)Bearer\s+[A-Za-z0-9._~+/=-]{8,}", "Bearer <redacted>"),
        (
            r"(?i)(api[_-]?key|access[_-]?token|refresh[_-]?token|auth[_-]?code|account[_-]?id)[:=]\s*[^\s,;]+",
            "$1=<redacted>",
        ),
        (r"sk-[A-Za-z0-9_-]{8,}", "sk-<redacted>"),
    ]
    .into_iter()
    .map(|(pattern, replacement)| {
        (
            Regex::new(pattern).expect("valid updater redaction regex"),
            replacement,
        )
    })
    .collect()
});

pub(crate) fn sanitize_updater_text(text: impl fmt::Display) -> String {
    let mut sanitized = text.to_string();
    for (regex, replacement) in UPDATER_REDACTIONS.iter() {
        sanitized = regex.replace_all(&sanitized, *replacement).into_owned();
    }
    sanitized
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::update_check::UpdateNotice;
    use std::sync::Mutex;

    fn available(tag: &str) -> UpdateCheckResult {
        UpdateCheckResult::Available(UpdateNotice {
            tag: tag.to_string(),
            version: tag.trim_start_matches('v').to_string(),
            commit: "0123456789abcdef0123456789abcdef01234567".to_string(),
            command: "ignored".to_string(),
        })
    }

    #[cfg(not(windows))]
    fn write_fake_command(dir: &std::path::Path, body: &str) -> std::path::PathBuf {
        let path = dir.join("fake-cargo.sh");
        std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut permissions = std::fs::metadata(&path).unwrap().permissions();
            permissions.set_mode(0o755);
            std::fs::set_permissions(&path, permissions).unwrap();
        }
        path
    }

    #[cfg(not(windows))]
    #[test]
    fn cargo_install_process_is_non_interactive_for_git_and_ssh() {
        let command = InstallCommand::for_commit("0123456789abcdef0123456789abcdef01234567");
        let process = install_process(&command);
        let envs = process
            .get_envs()
            .map(|(key, value)| {
                (
                    key.to_string_lossy().into_owned(),
                    value.map(|value| value.to_string_lossy().into_owned()),
                )
            })
            .collect::<std::collections::BTreeMap<_, _>>();

        assert_eq!(
            envs.get("GIT_TERMINAL_PROMPT"),
            Some(&Some("0".to_string()))
        );
        assert_eq!(envs.get("GIT_ASKPASS"), Some(&Some("true".to_string())));
        let ssh_command = envs
            .get("GIT_SSH_COMMAND")
            .and_then(Option::as_deref)
            .expect("GIT_SSH_COMMAND should be configured");
        assert!(ssh_command.contains("BatchMode=yes"));
        assert!(ssh_command.contains("NumberOfPasswordPrompts=0"));
        assert!(ssh_command.contains("StrictHostKeyChecking=yes"));
        assert!(ssh_command.contains("ConnectTimeout=2"));
    }

    #[test]
    fn install_env_allowlist_keeps_toolchain_vars_and_drops_secrets() {
        let mut command = Command::new("cargo");
        apply_install_env_allowlist_from(
            &mut command,
            [
                (OsString::from("PATH"), OsString::from("/bin")),
                (OsString::from("HOME"), OsString::from("/home/test")),
                (OsString::from("CARGO_HOME"), OsString::from("/cargo")),
                (OsString::from("RUSTUP_HOME"), OsString::from("/rustup")),
                (
                    OsString::from("SSH_AUTH_SOCK"),
                    OsString::from("/tmp/agent.sock"),
                ),
                (OsString::from("LANG"), OsString::from("en_US.UTF-8")),
                (OsString::from("LC_ALL"), OsString::from("C")),
                (OsString::from("MC_API_KEY"), OsString::from("secret")),
                (OsString::from("OPENAI_API_KEY"), OsString::from("secret")),
            ],
        );
        let envs = command
            .get_envs()
            .map(|(key, value)| {
                (
                    key.to_string_lossy().into_owned(),
                    value.map(|value| value.to_string_lossy().into_owned()),
                )
            })
            .collect::<std::collections::BTreeMap<_, _>>();

        assert_eq!(envs.get("PATH"), Some(&Some("/bin".to_string())));
        assert_eq!(envs.get("HOME"), Some(&Some("/home/test".to_string())));
        assert_eq!(envs.get("CARGO_HOME"), Some(&Some("/cargo".to_string())));
        assert_eq!(envs.get("RUSTUP_HOME"), Some(&Some("/rustup".to_string())));
        assert_eq!(
            envs.get("SSH_AUTH_SOCK"),
            Some(&Some("/tmp/agent.sock".to_string()))
        );
        assert_eq!(envs.get("LANG"), Some(&Some("en_US.UTF-8".to_string())));
        assert_eq!(envs.get("LC_ALL"), Some(&Some("C".to_string())));
        assert_eq!(envs.get("MC_API_KEY"), None);
        assert_eq!(envs.get("OPENAI_API_KEY"), None);
    }

    #[cfg(not(windows))]
    #[test]
    fn updater_bounds_child_output() {
        let temp = tempfile::TempDir::new().unwrap();
        let fake = write_fake_command(temp.path(), "head -c 20000 /dev/zero | tr '\\0' x; exit 7");
        let output = run_cargo_install(&InstallCommand {
            program: fake.display().to_string(),
            args: Vec::new(),
        })
        .unwrap();

        assert_eq!(output.status, 7);
        assert!(output.stdout.contains("output truncated"));
        assert!(output.stdout.len() < OUTPUT_LIMIT_BYTES + 256);
    }

    #[cfg(not(windows))]
    #[test]
    fn updater_timeout_terminates_process_tree() {
        let temp = tempfile::TempDir::new().unwrap();
        let marker = temp.path().join("late-marker");
        let marker_target = marker.display();
        let fake = write_fake_command(
            temp.path(),
            &format!("(sleep 1.5; printf late > {marker_target}) & sleep 5"),
        );
        let started = std::time::Instant::now();
        let output = run_cargo_install(&InstallCommand {
            program: fake.display().to_string(),
            args: Vec::new(),
        })
        .unwrap();

        assert_eq!(output.status, 124);
        assert!(output.stderr.contains("timed out"), "{}", output.stderr);
        assert!(started.elapsed() < std::time::Duration::from_secs(2));
        std::thread::sleep(std::time::Duration::from_millis(1700));
        assert!(!marker.exists());
    }

    #[test]
    fn constructs_authenticated_cargo_install_command_for_commit() {
        let command = InstallCommand::for_commit("0123456789abcdef0123456789abcdef01234567");
        assert_eq!(command.program(), "cargo");
        assert_eq!(
            command.args(),
            &[
                "install",
                "--git",
                "ssh://git@github.com/magimetal/magi-code.git",
                "--rev",
                "0123456789abcdef0123456789abcdef01234567",
                "--locked",
                "--force",
                "magi-code"
            ]
        );
        assert!(!command.display().contains("https://github.com"));
        assert!(!command.display().contains("--branch"));
        assert!(!command.display().contains("--tag"));
    }

    #[test]
    fn successful_update_uses_fake_runner_and_prints_progress() {
        let seen = Mutex::new(None);
        let mut output = Vec::new();
        run_with(&mut output, &|| available("v1.2.3"), &|command| {
            *seen.lock().unwrap() = Some(command.clone());
            Ok(CommandOutput::new(0, "installed", ""))
        })
        .unwrap();
        assert_eq!(
            seen.lock().unwrap().as_ref().unwrap().args()[4],
            "0123456789abcdef0123456789abcdef01234567"
        );
        let text = String::from_utf8(output).unwrap();
        assert!(text.contains("Checking for latest stable magi-code release..."));
        assert!(text.contains("Updating magi-code to v1.2.3..."));
        assert!(text.contains("Updated magi-code to v1.2.3."));
    }

    #[test]
    fn detached_update_prints_background_message() {
        let mut output = Vec::new();
        run_with(&mut output, &|| available("v1.2.3"), &|_| {
            Ok(CommandOutput::new(0, DETACHED_MARKER, ""))
        })
        .unwrap();
        let text = String::from_utf8(output).unwrap();
        assert!(text.contains("Update launched in the background."));
        assert!(text.contains("only confirms the updater started"));
        assert!(text.contains("magi-code --version"));
        assert!(text.contains("v1.2.3"));
        assert!(!text.contains("Updated magi-code to v1.2.3."));
    }

    #[test]
    fn runner_spawn_failure_returns_sanitized_update_guidance() {
        let mut output = Vec::new();
        let error = run_with(&mut output, &|| available("v1.2.3"), &|_| {
            anyhow::bail!("failed with token=secret Authorization: Bearer secretbearer")
        })
        .unwrap_err();
        let display = error.to_string();
        let debug = format!("{error:?}");
        let chain = error
            .chain()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("\n");

        assert!(display.contains("Cannot update: failed to run `cargo install"));
        assert!(display.contains("Confirm Cargo is installed and available on PATH"));
        for text in [&display, &debug, &chain] {
            assert!(!text.contains("secret"), "leaked secret: {text}");
            assert!(!text.contains("token=secret"), "leaked token: {text}");
            assert!(!text.contains("secretbearer"), "leaked bearer: {text}");
        }
    }

    #[test]
    fn up_to_date_does_not_run_cargo() {
        let mut output = Vec::new();
        run_with(&mut output, &|| UpdateCheckResult::UpToDate, &|_| {
            panic!("runner must not be called")
        })
        .unwrap();
        assert!(
            String::from_utf8(output)
                .unwrap()
                .contains("already up to date")
        );
    }

    #[test]
    fn non_zero_status_returns_sanitized_error_with_ssh_guidance() {
        let mut output = Vec::new();
        let error = run_with(&mut output, &|| available("v1.2.3"), &|_| {
            Ok(CommandOutput::new(
                128,
                "https://user:secret@example.invalid/repo.git?token=abc",
                "Permission denied (publickey). Authorization: Bearer secretbearer",
            ))
        })
        .unwrap_err()
        .to_string();
        assert!(error.contains("status 128"));
        assert!(error.contains("Permission denied (publickey)"));
        assert!(error.contains("GitHub SSH key access"));
        assert!(error.contains(AUTHENTICATED_GIT_URL));
        assert!(!error.contains("secret"));
        assert!(!error.contains("token=abc"));
    }

    #[test]
    fn non_zero_status_sanitizes_complete_output_before_truncating() {
        let mut output = Vec::new();
        let filler = "a".repeat(OUTPUT_LIMIT_BYTES);
        let tail = "z".repeat(OUTPUT_LIMIT_BYTES);
        let stdout = format!("https://user:credential-{filler}@example.invalid/repo.git\n{tail}");
        let error = run_with(&mut output, &|| available("v1.2.3"), &|_| {
            Ok(CommandOutput::new(128, stdout.clone(), ""))
        })
        .unwrap_err()
        .to_string();

        assert!(error.contains("[output truncated after"));
        assert!(error.contains("https://<redacted>@example.invalid/repo.git"));
        assert!(
            !error.contains("user:credential"),
            "leaked credential: {error}"
        );
    }

    #[test]
    fn redacts_common_credential_shapes_without_hiding_fixed_ssh_url() {
        let text = sanitize_updater_text(
            "https://user:secret@example.invalid/repo.git?access_token=abc&api_key=def \
             Authorization: Bearer bearersecretvalue refresh_token: refreshsecret auth_code=codesecret account_id: accountsecret \
             sk-placeholdersecret ssh://git@github.com/magimetal/magi-code.git Permission denied (publickey)",
        );
        for secret in [
            "secret",
            "abc",
            "def",
            "bearersecretvalue",
            "refreshsecret",
            "codesecret",
            "accountsecret",
            "placeholdersecret",
        ] {
            assert!(!text.contains(secret), "leaked {secret}: {text}");
        }
        assert!(text.contains("https://<redacted>@example.invalid/repo.git"));
        assert!(text.contains(AUTHENTICATED_GIT_URL));
        assert!(text.contains("Permission denied (publickey)"));
    }
}
