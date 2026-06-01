use crate::update_check::{CURRENT_VERSION, UpdateCheckResult, check_github_releases};
use anyhow::{Context, Result};
use regex::Regex;
use std::{fmt, io::Write, process::Command};
type ReleaseSource<'a> = dyn Fn() -> UpdateCheckResult + 'a;
type CommandRunner<'a> = dyn Fn(&InstallCommand) -> Result<CommandOutput> + 'a;

pub(crate) const AUTHENTICATED_GIT_URL: &str = "ssh://git@github.com/magimetal/magi-code.git";
const PACKAGE_NAME: &str = env!("CARGO_PKG_NAME");
const OUTPUT_LIMIT_BYTES: usize = 16 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct InstallCommand {
    program: String,
    args: Vec<String>,
}

impl InstallCommand {
    pub(crate) fn for_tag(tag: &str) -> Self {
        Self {
            program: "cargo".to_string(),
            args: vec![
                "install".to_string(),
                "--git".to_string(),
                AUTHENTICATED_GIT_URL.to_string(),
                "--tag".to_string(),
                tag.to_string(),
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

    let command = InstallCommand::for_tag(&notice.tag);
    writeln!(writer, "Updating magi-code to {}...", notice.tag)?;
    let output = command_runner(&command).with_context(|| {
        sanitize_updater_text(format!(
            "Cannot update: failed to run `{}`. Confirm Cargo is installed and available on PATH.",
            command.display()
        ))
    })?;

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

fn run_cargo_install(command: &InstallCommand) -> Result<CommandOutput> {
    let output = Command::new(command.program())
        .args(command.args())
        .output()
        .with_context(|| "cargo install process failed to start")?;
    Ok(CommandOutput::new(
        output.status.code().unwrap_or(1),
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    ))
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

pub(crate) fn sanitize_updater_text(text: impl fmt::Display) -> String {
    let mut sanitized = text.to_string();
    let replacements = [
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
    ];
    for (pattern, replacement) in replacements {
        let regex = Regex::new(pattern).expect("valid updater redaction regex");
        sanitized = regex.replace_all(&sanitized, replacement).into_owned();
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
            command: "ignored".to_string(),
        })
    }

    #[test]
    fn constructs_authenticated_cargo_install_command_for_tag() {
        let command = InstallCommand::for_tag("v1.2.3");
        assert_eq!(command.program(), "cargo");
        assert_eq!(
            command.args(),
            &[
                "install",
                "--git",
                "ssh://git@github.com/magimetal/magi-code.git",
                "--tag",
                "v1.2.3",
                "--locked",
                "--force",
                "magi-code"
            ]
        );
        assert!(!command.display().contains("https://github.com"));
        assert!(!command.display().contains("--branch"));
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
        assert_eq!(seen.lock().unwrap().as_ref().unwrap().args()[4], "v1.2.3");
        let text = String::from_utf8(output).unwrap();
        assert!(text.contains("Checking for latest stable magi-code release..."));
        assert!(text.contains("Updating magi-code to v1.2.3..."));
        assert!(text.contains("Updated magi-code to v1.2.3."));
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
