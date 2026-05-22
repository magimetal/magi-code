use serde::Deserialize;
use std::{fmt, time::Duration};

pub(crate) const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
pub(crate) const REPOSITORY: &str = "magimetal/magi-code";
const GITHUB_RELEASES_URL: &str = "https://api.github.com/repos/magimetal/magi-code/releases";
const CONNECT_TIMEOUT: Duration = Duration::from_secs(2);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(5);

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
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct UpdateNotice {
    pub(crate) tag: String,
    pub(crate) version: String,
    pub(crate) command: String,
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

pub(crate) fn install_command_for_tag(tag: &str) -> String {
    format!(
        "cargo install --git ssh://git@github.com/{REPOSITORY}.git --tag {tag} --locked --force"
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

pub(crate) fn select_newest_stable_release(releases: &[GitHubRelease]) -> Option<StableRelease> {
    releases
        .iter()
        .filter(|release| !release.prerelease)
        .filter_map(|release| {
            stable_version_from_tag(&release.tag_name).map(|version| StableRelease {
                tag: release.tag_name.clone(),
                version,
            })
        })
        .max_by_key(|release| release.version)
}

pub(crate) fn decide_update(
    current_version: &str,
    releases: &[GitHubRelease],
) -> UpdateCheckResult {
    let Some(current) = stable_version_from_tag(current_version) else {
        return UpdateCheckResult::Failed("current version is not stable SemVer".to_string());
    };
    let Some(latest) = select_newest_stable_release(releases) else {
        return UpdateCheckResult::UpToDate;
    };
    if latest.version > current {
        UpdateCheckResult::Available(UpdateNotice {
            tag: latest.tag.clone(),
            version: latest.version.to_string(),
            command: install_command_for_tag(&latest.tag),
        })
    } else {
        UpdateCheckResult::UpToDate
    }
}

pub(crate) fn check_github_releases() -> UpdateCheckResult {
    match fetch_github_releases() {
        Ok(releases) => decide_update(CURRENT_VERSION, &releases),
        Err(error) => UpdateCheckResult::Failed(error),
    }
}

pub(crate) fn check_github_for_update() -> UpdateCheckResult {
    check_github_releases()
}

fn fetch_github_releases() -> Result<Vec<GitHubRelease>, String> {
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
        Err(error) => return Err(sanitize_error(error)),
    };
    if !response.status().is_success() {
        return Err(format!(
            "GitHub update check failed with HTTP {}",
            response.status().as_u16()
        ));
    }
    response
        .json::<Vec<GitHubRelease>>()
        .map_err(sanitize_error)
}

pub(crate) fn sanitize_error(error: impl fmt::Display) -> String {
    let mut sanitized = error.to_string();
    if let Some(index) = sanitized.find('?') {
        sanitized.truncate(index);
    }
    for marker in [
        "Authorization",
        "Bearer",
        "token",
        "api_key",
        "access_token",
    ] {
        sanitized = sanitized.replace(marker, "[redacted]");
    }
    format!("GitHub update check failed: {sanitized}")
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
            decide_update("0.9.0", &[release("v0.9.1", false)]),
            UpdateCheckResult::Available(UpdateNotice { ref tag, .. }) if tag == "v0.9.1"
        ));
        assert_eq!(
            decide_update("0.9.1", &[release("v0.9.1", false)]),
            UpdateCheckResult::UpToDate
        );
        assert_eq!(
            decide_update("0.9.2", &[release("v0.9.1", false)]),
            UpdateCheckResult::UpToDate
        );
    }

    #[test]
    fn chooses_highest_stable_release_from_mixed_data() {
        let selected = select_newest_stable_release(&[
            release("main", false),
            release("v0.10.0-rc.1", true),
            release("v0.9.8", false),
            release("v0.10.0", false),
            release("nightly", false),
        ])
        .unwrap();
        assert_eq!(selected.tag, "v0.10.0");
    }

    #[test]
    fn update_notice_uses_immutable_tag_install_command() {
        let UpdateCheckResult::Available(notice) =
            decide_update("0.9.0", &[release("v0.9.1", false)])
        else {
            panic!("expected update notice");
        };
        assert_eq!(
            notice.command,
            "cargo install --git ssh://git@github.com/magimetal/magi-code.git --tag v0.9.1 --locked --force"
        );
    }

    #[test]
    fn sanitized_error_omits_queries_and_sensitive_markers() {
        let sanitized = sanitize_error(
            "request failed for https://api.github.com/repos?access_token=secret Authorization Bearer token raw-body",
        );
        assert!(!sanitized.contains("access_token=secret"));
        assert!(!sanitized.contains("Authorization"));
        assert!(!sanitized.contains("Bearer"));
        assert!(!sanitized.contains("token"));
        assert!(!sanitized.contains("raw-body"));
    }
}
