use crate::{
    agent::cancellation::AgentCancellation,
    tools::process::{
        BoundedChildProcessLimits, BoundedChildProcessOutput, run_bounded_child_process,
    },
};
use std::{
    ffi::OsStr,
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::Duration,
};

#[cfg(unix)]
use std::os::unix::process::CommandExt;

const AX_PROBE_TIMEOUT: Duration = Duration::from_millis(500);
const AX_PROBE_OUTPUT_MAX_BYTES: usize = 16 * 1024;
const AX_COMMAND: &str = "ax";
const AX_REQUIRED_OPTIONS: [&str; 10] = [
    "--outline",
    "--locate",
    "--text",
    "--attr",
    "--count",
    "--row",
    "--table",
    "--json-envelope",
    "--limit",
    "--offset",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AxExecutable {
    pub(crate) path: PathBuf,
    pub(crate) version: String,
}

pub(crate) fn detect_ax_executable(configured_path: Option<&Path>) -> Option<AxExecutable> {
    detect_ax_executable_with_path(configured_path, std::env::var_os("PATH").as_deref())
}

fn detect_ax_executable_with_path(
    configured_path: Option<&Path>,
    path: Option<&OsStr>,
) -> Option<AxExecutable> {
    let executable_path = match configured_path {
        Some(path) => resolve_executable_path(path)?,
        None => find_on_path(path)?,
    };

    let version_probe = run_probe(&executable_path, "--version")?;
    if !probe_succeeded(&version_probe) {
        return None;
    }
    let version = parse_supported_version(&version_probe.stdout)
        .or_else(|| parse_supported_version(&version_probe.stderr))?;

    let help_probe = run_probe(&executable_path, "--help")?;
    if !probe_succeeded(&help_probe) || !help_is_supported(&help_probe.stdout) {
        return None;
    }

    Some(AxExecutable {
        path: executable_path,
        version,
    })
}

fn resolve_executable_path(path: &Path) -> Option<PathBuf> {
    let metadata = fs::metadata(path).ok()?;
    if !metadata.is_file() {
        return None;
    }

    fs::canonicalize(path).ok().or_else(|| {
        if path.is_absolute() {
            Some(path.to_path_buf())
        } else {
            std::env::current_dir().ok().map(|cwd| cwd.join(path))
        }
    })
}

fn find_on_path(path: Option<&OsStr>) -> Option<PathBuf> {
    let path = path?;
    for directory in std::env::split_paths(path) {
        let candidate = directory.join(AX_COMMAND);
        if let Some(resolved) = resolve_executable_path(&candidate) {
            return Some(resolved);
        }

        #[cfg(windows)]
        {
            let candidate = directory.join("ax.exe");
            if let Some(resolved) = resolve_executable_path(&candidate) {
                return Some(resolved);
            }
        }
    }
    None
}

fn run_probe(path: &Path, argument: &str) -> Option<BoundedChildProcessOutput> {
    let mut command = Command::new(path);
    command
        .arg(argument)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    apply_ax_probe_env_allowlist(&mut command);
    #[cfg(unix)]
    command.process_group(0);

    let child = command.spawn().ok()?;
    run_bounded_child_process(
        child,
        BoundedChildProcessLimits {
            stdout_max_bytes: AX_PROBE_OUTPUT_MAX_BYTES,
            stderr_max_bytes: AX_PROBE_OUTPUT_MAX_BYTES,
            timeout: AX_PROBE_TIMEOUT,
            poll_interval: Duration::from_millis(10),
        },
        &AgentCancellation::default(),
    )
    .ok()
}

fn probe_succeeded(probe: &BoundedChildProcessOutput) -> bool {
    !probe.timed_out
        && !probe.stdout_truncated
        && !probe.stderr_truncated
        && probe.cleanup_warning.is_none()
        && probe.status.is_some_and(|status| status.success())
}

// Probes are deny-by-default: retain only variables needed by the executable and its OS.
fn apply_ax_probe_env_allowlist(command: &mut Command) {
    command.env_clear();
    for (key, value) in std::env::vars_os() {
        if allowed_ax_probe_env(&key) {
            command.env(key, value);
        }
    }
}

fn allowed_ax_probe_env(key: &OsStr) -> bool {
    let Some(key) = key.to_str() else {
        return false;
    };
    if matches!(key, "PATH" | "HOME" | "TMPDIR" | "LANG") || key.starts_with("LC_") {
        return true;
    }

    #[cfg(windows)]
    return matches!(key, "ComSpec" | "PATHEXT" | "SystemRoot" | "WINDIR");

    #[cfg(not(windows))]
    false
}

fn parse_supported_version(output: &str) -> Option<String> {
    output.split_whitespace().find_map(parse_version_token)
}

fn parse_version_token(raw: &str) -> Option<String> {
    let token = raw.trim_matches(|character: char| {
        matches!(
            character,
            '"' | '\'' | ',' | ';' | ':' | '(' | ')' | '[' | ']' | '.'
        )
    });
    let token = token
        .strip_prefix('v')
        .or_else(|| token.strip_prefix('V'))
        .unwrap_or(token);
    let (without_build, build) = match token.split_once('+') {
        Some((without_build, build)) => (without_build, Some(build)),
        None => (token, None),
    };
    if let Some(build) = build {
        validate_identifiers(build, false)?;
    }
    let (core, pre_release) = match without_build.split_once('-') {
        Some((core, pre_release)) => (core, Some(pre_release)),
        None => (without_build, None),
    };
    if let Some(pre_release) = pre_release {
        validate_identifiers(pre_release, true)?;
    }

    let mut components = core.split('.');
    let major = parse_numeric_component(components.next()?)?;
    let minor = parse_numeric_component(components.next()?)?;
    let patch = parse_numeric_component(components.next()?)?;
    if components.next().is_some() || major != 0 || minor != 1 || patch < 25 {
        return None;
    }
    if patch == 25 && pre_release.is_some() {
        return None;
    }
    Some(token.to_string())
}

fn parse_numeric_component(component: &str) -> Option<u64> {
    if component.is_empty()
        || (component.len() > 1 && component.starts_with('0'))
        || !component.bytes().all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    component.parse().ok()
}

fn validate_identifiers(value: &str, reject_numeric_leading_zero: bool) -> Option<()> {
    for identifier in value.split('.') {
        if identifier.is_empty()
            || !identifier
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
            || (reject_numeric_leading_zero
                && identifier.len() > 1
                && identifier.bytes().all(|byte| byte.is_ascii_digit())
                && identifier.starts_with('0'))
        {
            return None;
        }
    }
    Some(())
}

fn help_is_supported(help: &str) -> bool {
    help_identifies_ax(help)
        && help_supports_source_input(help)
        && AX_REQUIRED_OPTIONS
            .iter()
            .all(|option| help_has_option(help, option))
}

fn help_identifies_ax(help: &str) -> bool {
    help.lines().any(|line| {
        let line = line.trim();
        if line.is_empty() {
            return false;
        }
        let command_line = line
            .split_once(':')
            .filter(|(prefix, _)| prefix.trim().eq_ignore_ascii_case("usage"))
            .map_or(line, |(_, remainder)| remainder.trim());
        let command = command_line
            .split_whitespace()
            .next()
            .unwrap_or_default()
            .trim_matches(|character: char| matches!(character, '`' | '"' | '\''));
        command.eq_ignore_ascii_case(AX_COMMAND) || command.eq_ignore_ascii_case("ax.exe")
    })
}

fn help_supports_source_input(help: &str) -> bool {
    let usage_mentions_input = help.lines().any(|line| {
        let trimmed = line.trim();
        let is_usage = trimmed
            .split_once(':')
            .is_some_and(|(prefix, _)| prefix.trim().eq_ignore_ascii_case("usage"))
            || trimmed.eq_ignore_ascii_case(AX_COMMAND)
            || trimmed.to_ascii_lowercase().starts_with("ax ");
        is_usage
            && (contains_word(line, "source")
                || contains_word(line, "stdin")
                || usage_has_explicit_source_input(line))
    });
    usage_mentions_input || (contains_word(help, "source") && contains_word(help, "stdin"))
}

fn usage_has_explicit_source_input(line: &str) -> bool {
    let trimmed = line.trim();
    let usage = trimmed
        .split_once(':')
        .filter(|(prefix, _)| prefix.trim().eq_ignore_ascii_case("usage"))
        .map_or(trimmed, |(_, remainder)| remainder.trim());
    let command = usage
        .split_whitespace()
        .next()
        .unwrap_or_default()
        .trim_matches(|character: char| matches!(character, '`' | '"' | '\''));
    (command.eq_ignore_ascii_case(AX_COMMAND) || command.eq_ignore_ascii_case("ax.exe"))
        && usage
            .split_whitespace()
            .any(|token| token.eq_ignore_ascii_case("<url|file|->"))
}

fn contains_word(text: &str, word: &str) -> bool {
    text.split(|character: char| !character.is_ascii_alphanumeric())
        .any(|part| part.eq_ignore_ascii_case(word))
}

fn help_has_option(help: &str, option: &str) -> bool {
    help.match_indices(option).any(|(index, _)| {
        let before = help[..index].chars().next_back();
        let end = index + option.len();
        let after = help[end..].chars().next();
        !before.is_some_and(is_option_identifier_character)
            && !after.is_some_and(is_option_identifier_character)
    })
}

fn is_option_identifier_character(character: char) -> bool {
    character == '-' || character == '_' || character.is_ascii_alphanumeric()
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::{
        fs,
        os::unix::fs::PermissionsExt,
        path::Path,
        time::{Duration, Instant},
    };
    use tempfile::TempDir;

    fn make_executable(path: &Path) {
        let mut permissions = fs::metadata(path).unwrap().permissions();
        permissions.set_mode(0o755);
        fs::set_permissions(path, permissions).unwrap();
    }

    fn write_fake_ax(temp: &TempDir, version: &str, help: &str) -> std::path::PathBuf {
        let path = temp.path().join("fake-ax");
        let script = format!(
            "#!/bin/sh\ncase \"$1\" in\n  --version) printf '%s\\n' '{version}';;\n  --help) cat <<'AX_HELP'\n{help}\nAX_HELP\n    ;;\n  *) exit 2;;\nesac\n"
        );
        fs::write(&path, script).unwrap();
        make_executable(&path);
        path
    }

    const ACTUAL_AX_0_1_25_HELP: &str = "\
Usage: ax <url|file|-> [selector] [options]

Options:
  --outline
  --locate
  --text
  --attr
  --count
  --row
  --table
  --json-envelope
  --limit
  --offset
";

    fn valid_help(command: &str) -> String {
        format!(
            "{command} - source inspection\nUsage: {command} [OPTIONS] [SOURCE]\nRead SOURCE or stdin.\n    --outline\n    --locate\n    --text\n    --attr\n    --count\n    --row\n    --table\n    --json-envelope\n    --limit\n    --offset\n"
        )
    }

    #[test]
    fn accepts_supported_ax_version_and_help() {
        let temp = TempDir::new().unwrap();
        let fake = write_fake_ax(&temp, "ax 0.1.25", &valid_help("ax"));

        let executable = detect_ax_executable(Some(&fake)).expect("fake ax should be accepted");

        assert_eq!(executable.version, "0.1.25");
        assert_eq!(executable.path, fs::canonicalize(fake).unwrap());
    }

    #[test]
    fn accepts_actual_ax_help_and_requires_all_generated_capabilities() {
        let temp = TempDir::new().unwrap();
        let fake = write_fake_ax(&temp, "ax 0.1.25", ACTUAL_AX_0_1_25_HELP);

        let executable =
            detect_ax_executable(Some(&fake)).expect("representative ax help should be accepted");
        assert_eq!(executable.version, "0.1.25");

        for option in AX_REQUIRED_OPTIONS {
            let missing_option = ACTUAL_AX_0_1_25_HELP.replace(&format!("  {option}\n"), "");
            assert!(
                !help_is_supported(&missing_option),
                "help without {option} should be rejected"
            );
        }

        let missing_source_syntax = ACTUAL_AX_0_1_25_HELP.replace("<url|file|->", "<url>");
        assert!(!help_is_supported(&missing_source_syntax));
    }

    #[test]
    fn rejects_versions_outside_supported_range() {
        for version in ["0.1.24", "0.1.25-alpha.1", "0.2.0", "1.0.0"] {
            let temp = TempDir::new().unwrap();
            let fake = write_fake_ax(&temp, version, &valid_help("ax"));
            assert!(
                detect_ax_executable(Some(&fake)).is_none(),
                "version {version} should be rejected"
            );
        }
    }

    #[test]
    fn rejects_wrong_help_identity_or_capabilities() {
        let temp = TempDir::new().unwrap();
        let wrong_identity = write_fake_ax(&temp, "0.1.25", &valid_help("other"));
        assert!(detect_ax_executable(Some(&wrong_identity)).is_none());

        let missing_option = write_fake_ax(
            &temp,
            "0.1.25",
            &valid_help("ax").replace("    --table\n", ""),
        );
        assert!(detect_ax_executable(Some(&missing_option)).is_none());
    }

    #[test]
    fn configured_path_takes_precedence_over_path_lookup() {
        let temp = TempDir::new().unwrap();
        let path_dir = temp.path().join("path");
        fs::create_dir(&path_dir).unwrap();
        let path_source_temp = TempDir::new().unwrap();
        let path_source = write_fake_ax(&path_source_temp, "0.1.25", &valid_help("ax"));
        let path_candidate = path_dir.join("ax");
        fs::copy(path_source, &path_candidate).unwrap();
        make_executable(&path_candidate);
        let configured = write_fake_ax(&temp, "0.1.24", &valid_help("ax"));

        assert!(
            detect_ax_executable_with_path(Some(&configured), Some(path_dir.as_os_str())).is_none(),
            "an unsupported configured binary must not fall back to PATH"
        );
        assert_eq!(
            detect_ax_executable_with_path(None, Some(path_dir.as_os_str()))
                .unwrap()
                .path,
            fs::canonicalize(path_candidate).unwrap()
        );
    }

    #[test]
    fn missing_or_non_file_candidates_return_none() {
        let temp = TempDir::new().unwrap();
        assert!(detect_ax_executable_with_path(None, Some(temp.path().as_os_str())).is_none());
        assert!(detect_ax_executable(Some(temp.path())).is_none());
    }

    #[test]
    fn probe_timeout_returns_none_without_waiting_for_script_exit() {
        let temp = TempDir::new().unwrap();
        let fake = temp.path().join("slow-ax");
        fs::write(&fake, "#!/bin/sh\nsleep 2\n").unwrap();
        make_executable(&fake);

        let started = Instant::now();
        assert!(detect_ax_executable(Some(&fake)).is_none());
        assert!(
            started.elapsed() < Duration::from_secs(3),
            "probe exceeded bounded timeout: {:?}",
            started.elapsed()
        );
    }
}
