use crate::{
    output::redact_sensitive_text,
    tools::process::{
        recv_pipe_reader_with_timeout, spawn_bounded_pipe_reader, terminate_child_tree_and_wait,
    },
};
use serde::Deserialize;
use std::{
    fmt, io,
    process::{Command, Output, Stdio},
    sync::{Arc, atomic::AtomicBool},
    thread,
    time::{Duration, Instant},
};

#[cfg(unix)]
use std::os::unix::process::CommandExt;

pub(crate) const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
pub(crate) const REPOSITORY: &str = "magimetal/magi-code";
const GITHUB_RELEASES_URL: &str = "https://api.github.com/repos/magimetal/magi-code/releases";
const AUTHENTICATED_GIT_URL: &str = "ssh://git@github.com/magimetal/magi-code.git";
const PACKAGE_NAME: &str = env!("CARGO_PKG_NAME");
const CONNECT_TIMEOUT: Duration = Duration::from_secs(2);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(5);
const GIT_COMMAND_TIMEOUT: Duration = Duration::from_secs(5);
const GIT_SSH_COMMAND: &str = "ssh -o BatchMode=yes -o NumberOfPasswordPrompts=0 -o StrictHostKeyChecking=yes -o ConnectTimeout=2";

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct StableVersion {
    major: u64,
    minor: u64,
    patch: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct StableRelease {
    pub(crate) tag: String,
    pub(crate) version: StableVersion,
    pub(crate) commit: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct UpdateNotice {
    pub(crate) tag: String,
    pub(crate) version: String,
    pub(crate) commit: String,
    pub(crate) command: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct GitTagRef {
    commit: String,
    tag: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum UpdateCheckResult {
    Available(UpdateNotice),
    UpToDate,
    Failed(String),
}

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct GitHubRelease {
    tag_name: String,
    #[serde(default)]
    prerelease: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum ReleaseFetchError {
    HttpStatus(u16),
    Other(String),
}

impl ReleaseFetchError {
    fn message(&self) -> String {
        match self {
            Self::HttpStatus(status) => format!("GitHub update check failed with HTTP {status}"),
            Self::Other(error) => error.clone(),
        }
    }
}

impl StableVersion {
    fn display(self) -> String {
        format!("{}.{}.{}", self.major, self.minor, self.patch)
    }
}

impl fmt::Display for StableVersion {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.display())
    }
}

pub(crate) fn install_command_for_tag(tag: &str, commit: &str) -> String {
    format!(
        "cargo install --git ssh://git@github.com/{REPOSITORY}.git --rev {commit} --locked --force {PACKAGE_NAME} # {tag}"
    )
}

pub(crate) fn stable_version_from_tag(tag: &str) -> Option<StableVersion> {
    let version = tag.strip_prefix('v').unwrap_or(tag);
    if version.is_empty()
        || version.contains('-')
        || version.contains('+')
        || version.eq_ignore_ascii_case("main")
    {
        return None;
    }
    let mut parts = version.split('.');
    let major = parse_component(parts.next()?)?;
    let minor = parse_component(parts.next()?)?;
    let patch = parse_component(parts.next()?)?;
    if parts.next().is_some() {
        return None;
    }
    Some(StableVersion {
        major,
        minor,
        patch,
    })
}

fn parse_component(component: &str) -> Option<u64> {
    if component.is_empty()
        || (component.len() > 1 && component.starts_with('0'))
        || !component.chars().all(|char| char.is_ascii_digit())
    {
        return None;
    }
    component.parse().ok()
}

#[cfg(test)]
pub(crate) fn select_newest_stable_release(
    releases: &[GitHubRelease],
    tags: &[GitTagRef],
) -> Option<StableRelease> {
    releases
        .iter()
        .filter(|release| !release.prerelease)
        .filter_map(|release| stable_release_for_tag(&release.tag_name, tags))
        .max_by_key(|release| release.version)
}

fn select_newest_stable_tag<'a>(
    tags: impl IntoIterator<Item = &'a GitTagRef>,
) -> Option<StableRelease> {
    tags.into_iter()
        .filter_map(stable_release_for_tag_ref)
        .max_by_key(|release| release.version)
}

fn stable_release_for_tag(tag: &str, tags: &[GitTagRef]) -> Option<StableRelease> {
    let tag_ref = tags.iter().find(|tag_ref| tag_ref.tag == tag)?;
    stable_release_for_tag_ref(tag_ref)
}

fn stable_release_for_tag_ref(tag_ref: &GitTagRef) -> Option<StableRelease> {
    stable_version_from_tag(&tag_ref.tag).map(|version| StableRelease {
        tag: tag_ref.tag.clone(),
        version,
        commit: tag_ref.commit.clone(),
    })
}

pub(crate) fn parse_git_tag_refs(output: &str) -> Vec<GitTagRef> {
    output
        .lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            let commit = fields.next()?;
            let ref_name = fields.next()?;
            let tag = ref_name.strip_prefix("refs/tags/")?;
            Some(GitTagRef {
                commit: commit.to_string(),
                tag: tag.to_string(),
            })
        })
        .collect()
}

pub(crate) fn decide_update(
    current_version: &str,
    releases: &[GitHubRelease],
    tags: &[GitTagRef],
) -> UpdateCheckResult {
    if stable_version_from_tag(current_version).is_none() {
        return UpdateCheckResult::Failed("current version is not stable SemVer".to_string());
    }
    let current = stable_version_from_tag(current_version)
        .expect("current version was validated before update comparison");
    let Some(latest_release) = releases
        .iter()
        .filter(|release| !release.prerelease)
        .filter_map(|release| {
            stable_version_from_tag(&release.tag_name)
                .map(|version| (release.tag_name.as_str(), version))
        })
        .max_by_key(|(_, version)| *version)
    else {
        return UpdateCheckResult::UpToDate;
    };
    if latest_release.1 <= current {
        return UpdateCheckResult::UpToDate;
    }
    let Some(latest) = stable_release_for_tag(latest_release.0, tags) else {
        return UpdateCheckResult::Failed(format!(
            "authenticated SSH git tag lookup did not return selected release tag {}",
            latest_release.0
        ));
    };
    decide_update_for_latest(current_version, latest)
}

fn decide_update_for_tags(current_version: &str, tags: &[GitTagRef]) -> UpdateCheckResult {
    if stable_version_from_tag(current_version).is_none() {
        return UpdateCheckResult::Failed("current version is not stable SemVer".to_string());
    }
    let Some(latest) = select_newest_stable_tag(tags) else {
        return UpdateCheckResult::UpToDate;
    };
    decide_update_for_latest(current_version, latest)
}

fn decide_update_for_latest(current_version: &str, latest: StableRelease) -> UpdateCheckResult {
    let current = stable_version_from_tag(current_version)
        .expect("current version was validated before update comparison");
    if latest.version > current {
        UpdateCheckResult::Available(UpdateNotice {
            tag: latest.tag.clone(),
            version: latest.version.to_string(),
            commit: latest.commit.clone(),
            command: install_command_for_tag(&latest.tag, &latest.commit),
        })
    } else {
        UpdateCheckResult::UpToDate
    }
}

pub(crate) fn check_github_releases() -> UpdateCheckResult {
    check_for_update_with_sources(
        CURRENT_VERSION,
        fetch_github_releases,
        fetch_authenticated_git_tags,
    )
}

pub(crate) fn check_github_for_update() -> UpdateCheckResult {
    check_github_releases()
}

fn check_for_update_with_sources(
    current_version: &str,
    release_source: impl FnOnce() -> Result<Vec<GitHubRelease>, ReleaseFetchError>,
    tag_source: impl FnOnce() -> Result<Vec<GitTagRef>, String>,
) -> UpdateCheckResult {
    match release_source() {
        Ok(releases) => match tag_source() {
            Ok(tags) => decide_update(current_version, &releases, &tags),
            Err(error) => UpdateCheckResult::Failed(format!(
                "GitHub releases lookup succeeded; authenticated SSH git tag lookup failed: {error}"
            )),
        },
        Err(ReleaseFetchError::HttpStatus(404)) => match tag_source() {
            Ok(tags) => decide_update_for_tags(current_version, &tags),
            Err(error) => UpdateCheckResult::Failed(format!(
                "GitHub update check failed with HTTP 404; authenticated SSH git tag lookup failed: {error}"
            )),
        },
        Err(error) => UpdateCheckResult::Failed(error.message()),
    }
}

fn fetch_github_releases() -> Result<Vec<GitHubRelease>, ReleaseFetchError> {
    let response = reqwest::blocking::Client::builder()
        .connect_timeout(CONNECT_TIMEOUT)
        .timeout(REQUEST_TIMEOUT)
        .build()
        .and_then(|client| {
            client
                .get(GITHUB_RELEASES_URL)
                .header("accept", "application/vnd.github+json")
                .header("user-agent", format!("magi-code/{CURRENT_VERSION}"))
                .send()
        });
    let response = match response {
        Ok(response) => response,
        Err(error) => return Err(ReleaseFetchError::Other(sanitize_error(error))),
    };
    if !response.status().is_success() {
        return Err(ReleaseFetchError::HttpStatus(response.status().as_u16()));
    }
    response
        .json::<Vec<GitHubRelease>>()
        .map_err(|error| ReleaseFetchError::Other(sanitize_error(error)))
}

fn fetch_authenticated_git_tags() -> Result<Vec<GitTagRef>, String> {
    let output = run_command_with_timeout(
        authenticated_git_tags_command(),
        GIT_COMMAND_TIMEOUT,
        "authenticated SSH git tag lookup",
    )
    .map_err(|error| {
        format!("failed to run `git ls-remote --tags --refs {AUTHENTICATED_GIT_URL}`: {error}")
    })?;
    if !output.status.success() {
        let status = output.status.code().unwrap_or(1);
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(sanitize_error(format!(
            "git ls-remote exited with status {status}: {}",
            stderr.trim()
        )));
    }
    Ok(parse_git_tag_refs(&String::from_utf8_lossy(&output.stdout)))
}

fn authenticated_git_tags_command() -> Command {
    let mut command = Command::new("git");
    command
        .args(["ls-remote", "--tags", "--refs", AUTHENTICATED_GIT_URL])
        // Keep update discovery safe for CLI/TUI startup. Git must not prompt for
        // credentials, and SSH must fail quickly/non-interactively instead of
        // waiting on passwords, host-key prompts, or a slow network path.
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_ASKPASS", "true")
        .env("GIT_SSH_COMMAND", GIT_SSH_COMMAND);
    #[cfg(unix)]
    {
        command.process_group(0);
    }
    command
}

fn run_command_with_timeout(
    mut command: Command,
    timeout: Duration,
    description: &str,
) -> io::Result<Output> {
    let mut child = command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| io::Error::other("child stdout pipe unavailable"))?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| io::Error::other("child stderr pipe unavailable"))?;
    let stdout_truncated = Arc::new(AtomicBool::new(false));
    let stderr_truncated = Arc::new(AtomicBool::new(false));
    let stdout_rx = spawn_bounded_pipe_reader(stdout, 16 * 1024, Arc::clone(&stdout_truncated));
    let stderr_rx = spawn_bounded_pipe_reader(stderr, 16 * 1024, Arc::clone(&stderr_truncated));
    let start = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait()? {
            let _ = terminate_child_tree_and_wait(&mut child);
            break status;
        }
        if start.elapsed() >= timeout {
            let _ = terminate_child_tree_and_wait(&mut child);
            let _ = recv_pipe_reader_with_timeout(stdout_rx);
            let _ = recv_pipe_reader_with_timeout(stderr_rx);
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                format!("{description} timed out after {}s", timeout.as_secs()),
            ));
        }
        thread::sleep(Duration::from_millis(25));
    };
    let stdout_result = recv_pipe_reader_with_timeout(stdout_rx);
    let stderr_result = recv_pipe_reader_with_timeout(stderr_rx);
    Ok(Output {
        status,
        stdout: stdout_result.output.into_bytes(),
        stderr: stderr_result.output.into_bytes(),
    })
}

pub(crate) fn sanitize_error(error: impl fmt::Display) -> String {
    let mut sanitized = error.to_string();
    if let Some(index) = sanitized.find('?') {
        sanitized.truncate(index);
    }
    format!(
        "GitHub update check failed: {}",
        redact_sensitive_text(&sanitized)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(tag_name: &str, prerelease: bool) -> GitHubRelease {
        GitHubRelease {
            tag_name: tag_name.to_string(),
            prerelease,
        }
    }

    fn tag_ref(commit: &str, tag: &str) -> GitTagRef {
        GitTagRef {
            commit: commit.to_string(),
            tag: tag.to_string(),
        }
    }

    #[test]
    fn parses_only_stable_semver_tags() {
        assert_eq!(
            stable_version_from_tag("v0.9.1").unwrap().to_string(),
            "0.9.1"
        );
        assert_eq!(
            stable_version_from_tag("0.9.1").unwrap().to_string(),
            "0.9.1"
        );
        for tag in [
            "v0.9.1-rc.1",
            "0.9.1+build",
            "main",
            "nightly",
            "v1.2",
            "v1.two.3",
            "v01.2.3",
            "v1.02.3",
            "v1.2.03",
        ] {
            assert!(
                stable_version_from_tag(tag).is_none(),
                "{tag} should be rejected"
            );
        }
    }

    #[test]
    fn decides_newer_equal_and_older_cases() {
        assert!(matches!(
            decide_update(
                "0.9.0",
                &[release("v0.9.1", false)],
                &[tag_ref("abc123", "v0.9.1")]
            ),
            UpdateCheckResult::Available(UpdateNotice { ref tag, ref commit, .. }) if tag == "v0.9.1" && commit == "abc123"
        ));
        assert_eq!(
            decide_update(
                "0.9.1",
                &[release("v0.9.1", false)],
                &[tag_ref("abc123", "v0.9.1")]
            ),
            UpdateCheckResult::UpToDate
        );
        assert_eq!(
            decide_update(
                "0.9.2",
                &[release("v0.9.1", false)],
                &[tag_ref("abc123", "v0.9.1")]
            ),
            UpdateCheckResult::UpToDate
        );
    }

    #[test]
    fn chooses_highest_stable_release_from_mixed_data() {
        let selected = select_newest_stable_release(
            &[
                release("main", false),
                release("v0.10.0-rc.1", true),
                release("v0.9.8", false),
                release("v0.10.0", false),
                release("nightly", false),
            ],
            &[
                tag_ref("aaa", "v0.9.8"),
                tag_ref("bbb", "v0.10.0"),
                tag_ref("ccc", "v0.10.0-rc.1"),
            ],
        )
        .unwrap();
        assert_eq!(selected.tag, "v0.10.0");
    }

    #[test]
    fn update_notice_uses_immutable_commit_install_command() {
        let UpdateCheckResult::Available(notice) = decide_update(
            "0.9.0",
            &[release("v0.9.1", false)],
            &[tag_ref("abc123", "v0.9.1")],
        ) else {
            panic!("expected update notice");
        };
        assert_eq!(notice.commit, "abc123");
        assert_eq!(
            notice.command,
            "cargo install --git ssh://git@github.com/magimetal/magi-code.git --rev abc123 --locked --force magi-code # v0.9.1"
        );
    }

    #[test]
    fn parses_git_tag_refs_from_ls_remote_output() {
        let tags = parse_git_tag_refs(
            "abc123\trefs/tags/v0.10.1\n\
             def456 refs/tags/v0.10.2\n\
             ignored refs/heads/main\n\
             ghi789\trefs/tags/v0.11.0-rc.1\n",
        );
        assert_eq!(
            tags,
            vec![
                tag_ref("abc123", "v0.10.1"),
                tag_ref("def456", "v0.10.2"),
                tag_ref("ghi789", "v0.11.0-rc.1")
            ]
        );
    }

    #[test]
    fn authenticated_git_tag_command_is_non_interactive_and_bounded() {
        let command = authenticated_git_tags_command();
        let args = command
            .get_args()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect::<Vec<_>>();
        assert_eq!(
            args,
            vec!["ls-remote", "--tags", "--refs", AUTHENTICATED_GIT_URL]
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
        assert!(GIT_COMMAND_TIMEOUT <= REQUEST_TIMEOUT);
    }

    #[cfg(unix)]
    #[test]
    fn command_timeout_returns_before_slow_process_can_hang_startup() {
        let temp = tempfile::TempDir::new().unwrap();
        let marker = temp.path().join("late-marker");
        let mut command = Command::new("sh");
        command.args(["-c", "(sleep 0.3; printf late > late-marker) & sleep 1"]);
        #[cfg(unix)]
        {
            command.current_dir(temp.path()).process_group(0);
        }

        let start = Instant::now();
        let error =
            run_command_with_timeout(command, Duration::from_millis(50), "test slow command")
                .expect_err("slow command should time out");

        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
        assert!(start.elapsed() < Duration::from_secs(1));
        thread::sleep(Duration::from_millis(500));
        assert!(
            !marker.exists(),
            "timeout cleanup must kill descendant ssh/git helper processes"
        );
    }

    #[test]
    fn ssh_tag_fallback_after_404_reports_available_latest_stable() {
        let result = check_for_update_with_sources(
            "0.10.1",
            || Err(ReleaseFetchError::HttpStatus(404)),
            || {
                Ok(vec![
                    tag_ref("abc123", "v0.10.2"),
                    tag_ref("def456", "v0.11.0-rc.1"),
                ])
            },
        );
        assert!(matches!(
            result,
            UpdateCheckResult::Available(UpdateNotice { ref tag, ref version, ref commit, .. })
                if tag == "v0.10.2" && version == "0.10.2" && commit == "abc123"
        ));
    }

    #[test]
    fn ssh_tag_fallback_after_404_reports_up_to_date_when_no_newer_stable_tag() {
        let result = check_for_update_with_sources(
            "0.10.1",
            || Err(ReleaseFetchError::HttpStatus(404)),
            || {
                Ok(vec![
                    tag_ref("abc123", "v0.10.1"),
                    tag_ref("def456", "v0.10.2-rc.1"),
                ])
            },
        );
        assert_eq!(result, UpdateCheckResult::UpToDate);
    }

    #[test]
    fn ssh_tag_fallback_failure_keeps_private_repo_context() {
        let result = check_for_update_with_sources(
            "0.10.1",
            || Err(ReleaseFetchError::HttpStatus(404)),
            || Err("Permission denied (publickey)".to_string()),
        );
        let UpdateCheckResult::Failed(error) = result else {
            panic!("expected failure");
        };
        assert!(error.contains("HTTP 404"));
        assert!(error.contains("authenticated SSH git tag lookup failed"));
        assert!(error.contains("Permission denied (publickey)"));
    }

    #[test]
    fn non_404_release_error_does_not_run_ssh_fallback() {
        let result = check_for_update_with_sources(
            "0.10.1",
            || Err(ReleaseFetchError::HttpStatus(500)),
            || panic!("fallback should only run for private/404 release lookup failures"),
        );
        assert_eq!(
            result,
            UpdateCheckResult::Failed("GitHub update check failed with HTTP 500".to_string())
        );
    }

    #[test]
    fn sanitized_error_omits_queries_and_sensitive_markers() {
        let sanitized = sanitize_error(
            "request failed for https://api.github.com/repos?access_token=sk-querySecret123456&raw-body=secret",
        );

        assert!(sanitized.starts_with("GitHub update check failed: "));
        assert!(sanitized.contains("https://api.github.com/repos"));
        assert!(!sanitized.contains("access_token="));
        assert!(!sanitized.contains("sk-querySecret"));
        assert!(!sanitized.contains("raw-body"));
    }

    #[test]
    fn sanitized_error_redacts_assigned_sensitive_values_and_case_variants() {
        let sanitized = sanitize_error(
            "request failed: api_key=sk-lowerSecret123456 API_KEY=sk-upperSecret123456 Authorization: Bearer bearerSecret123456",
        );

        assert!(sanitized.starts_with(
            "GitHub update check failed: request failed: api_key=<redacted> API_KEY=<redacted> Authorization: <redacted>"
        ));
        assert!(!sanitized.contains("Bearer"));
        assert!(!sanitized.contains("sk-lowerSecret"));
        assert!(!sanitized.contains("sk-upperSecret"));
        assert!(!sanitized.contains("bearerSecret"));
    }
}
