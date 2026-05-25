use super::{
    ToolResult, ToolResultDisplay, ToolRuntime,
    args::{BASH_STDERR_MAX_BYTES, BASH_STDOUT_MAX_BYTES, BashArgs},
    contract::{metadata_key as meta, tool_name},
    process::{CleanupOutcome, read_bounded_pipe, terminate_child_tree_and_wait},
};
use serde_json::json;
use std::{
    io,
    path::Path,
    process::{Child, Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

#[cfg(unix)]
use std::os::unix::process::CommandExt;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ShellInvocation {
    program: &'static str,
    args: &'static [&'static str],
}

#[cfg(unix)]
fn shell_invocations() -> &'static [ShellInvocation] {
    &[ShellInvocation {
        program: "/bin/bash",
        args: &["-lc"],
    }]
}

#[cfg(windows)]
fn shell_invocations() -> &'static [ShellInvocation] {
    &[
        ShellInvocation {
            program: "pwsh",
            args: &["-NoProfile", "-NonInteractive", "-Command"],
        },
        ShellInvocation {
            program: "powershell.exe",
            args: &["-NoProfile", "-NonInteractive", "-Command"],
        },
    ]
}

#[cfg(not(any(unix, windows)))]
fn shell_invocations() -> &'static [ShellInvocation] {
    &[]
}

fn spawn_platform_shell(command: &str, cwd: &Path) -> io::Result<Child> {
    try_shell_invocations(shell_invocations(), |invocation| {
        let mut command_builder = Command::new(invocation.program);
        command_builder
            .args(invocation.args)
            .arg(command)
            .current_dir(cwd)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(unix)]
        {
            // Put the shell in a new process group so timeout cleanup can signal descendants
            // launched by this shell without touching unrelated process groups.
            command_builder.process_group(0);
        }
        command_builder.spawn()
    })
}

fn try_shell_invocations<T>(
    invocations: &[ShellInvocation],
    mut spawn: impl FnMut(&ShellInvocation) -> io::Result<T>,
) -> io::Result<T> {
    let mut last_not_found = None;
    for invocation in invocations {
        match spawn(invocation) {
            Ok(child) => return Ok(child),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                last_not_found = Some(error);
            }
            Err(error) => return Err(error),
        }
    }
    Err(last_not_found.unwrap_or_else(|| {
        io::Error::new(
            io::ErrorKind::Unsupported,
            "shell execution is unsupported on this platform",
        )
    }))
}

impl ToolRuntime {
    pub(super) fn bash(&self, args: BashArgs) -> anyhow::Result<ToolResult> {
        args.validate()?;
        let command = args
            .effective_command()
            .expect("validated command")
            .to_string();
        self.preflight_bash_cwd_scope(&command)?;
        let timeout = Duration::from_secs(args.timeout.unwrap_or(30));
        let mut child = spawn_platform_shell(&command, &self.cwd)?;
        let stdout_pipe = child
            .stdout
            .take()
            .ok_or_else(|| anyhow::anyhow!("bash stdout pipe unavailable"))?;
        let stderr_pipe = child
            .stderr
            .take()
            .ok_or_else(|| anyhow::anyhow!("bash stderr pipe unavailable"))?;
        let stdout_truncated = Arc::new(AtomicBool::new(false));
        let stdout_truncated_for_reader = Arc::clone(&stdout_truncated);
        let stdout_handle = thread::spawn(move || {
            read_bounded_pipe(
                stdout_pipe,
                BASH_STDOUT_MAX_BYTES,
                stdout_truncated_for_reader,
            )
        });
        let stderr_truncated = Arc::new(AtomicBool::new(false));
        let stderr_truncated_for_reader = Arc::clone(&stderr_truncated);
        let stderr_handle = thread::spawn(move || {
            read_bounded_pipe(
                stderr_pipe,
                BASH_STDERR_MAX_BYTES,
                stderr_truncated_for_reader,
            )
        });
        let start = Instant::now();
        let mut timed_out = false;
        let cleanup = loop {
            if let Some(status) = child.try_wait()? {
                break CleanupOutcome::completed(Some(status));
            }
            if stdout_truncated.load(Ordering::Relaxed) || stderr_truncated.load(Ordering::Relaxed)
            {
                break terminate_child_tree_and_wait(&mut child)?;
            }
            if start.elapsed() >= timeout {
                timed_out = true;
                break terminate_child_tree_and_wait(&mut child)?;
            }
            thread::sleep(Duration::from_millis(20));
        };
        let stdout = stdout_handle.join().unwrap_or_default();
        let stderr = stderr_handle.join().unwrap_or_default();
        let stdout_truncated = stdout_truncated.load(Ordering::Relaxed);
        let stderr_truncated = stderr_truncated.load(Ordering::Relaxed);
        let exit_code = if timed_out {
            None
        } else {
            cleanup.status.as_ref().and_then(|status| status.code())
        };
        let mut content = format!("stdout:\n{stdout}\nstderr:\n{stderr}");
        if stdout_truncated || stderr_truncated {
            content.push_str(&format!(
                "\n[output truncated: stdout limit {BASH_STDOUT_MAX_BYTES} bytes, stderr limit {BASH_STDERR_MAX_BYTES} bytes]"
            ));
        }
        if let Some(cleanup_warning) = &cleanup.cleanup_warning {
            content.push_str("\n[");
            content.push_str(cleanup_warning);
            content.push(']');
        }
        Ok(ToolResult {
            tool_name: tool_name::BASH.to_string(),
            success: cleanup
                .status
                .as_ref()
                .is_some_and(|status| status.success())
                && !timed_out
                && !stdout_truncated
                && !stderr_truncated
                && cleanup.cleanup_warning.is_none(),
            content,
            metadata: json!({(meta::EXIT_CODE): exit_code, (meta::TIMED_OUT): timed_out, (meta::STDOUT): stdout, (meta::STDERR): stderr, (meta::STDOUT_TRUNCATED): stdout_truncated, (meta::STDERR_TRUNCATED): stderr_truncated, (meta::STDOUT_LIMIT_BYTES): BASH_STDOUT_MAX_BYTES, (meta::STDERR_LIMIT_BYTES): BASH_STDERR_MAX_BYTES, (meta::CLEANUP_WARNING): cleanup.cleanup_warning}),
            display: ToolResultDisplay::default(),
        })
    }

    pub(super) fn preflight_bash_cwd_scope(&self, command: &str) -> anyhow::Result<()> {
        // Conservative MVP preflight only; this is not an OS sandbox. Deny shell
        // expansion and path escape forms before execution as accidental guardrails.
        if let Some(denied) = command
            .chars()
            .find(|ch| matches!(ch, '$' | '~' | '`' | '{' | '}'))
        {
            anyhow::bail!(
                "bash command rejected by cwd-scope preflight: denied shell expansion character '{denied}'"
            );
        }

        for token in shell_like_tokens(command) {
            if token == "cd" {
                anyhow::bail!("bash command rejected by cwd-scope preflight: unsafe cd target");
            }
            if let Some(target) = token.strip_prefix("cd ")
                && target != "."
            {
                anyhow::bail!("bash command rejected by cwd-scope preflight: unsafe cd target");
            }

            for word in token.split_whitespace() {
                if has_parent_directory_component(word) {
                    anyhow::bail!(
                        "bash command rejected by cwd-scope preflight: parent-directory path component"
                    );
                }
                if is_absolute_or_drive_qualified_path(word) && !self.bash_absolute_paths {
                    anyhow::bail!(
                        "bash command rejected by cwd-scope preflight: absolute path (tools.bash.absolute_paths is false)"
                    );
                }
            }
        }
        Ok(())
    }
}

fn has_parent_directory_component(word: &str) -> bool {
    let word = cwd_scope_path_candidate(word);
    let normalized = word.replace('\\', "/");
    normalized == ".."
        || normalized.starts_with("../")
        || normalized.contains("/../")
        || normalized.ends_with("/..")
}

fn is_absolute_or_drive_qualified_path(word: &str) -> bool {
    let word = cwd_scope_path_candidate(word);
    word.starts_with('/') || word.starts_with('\\') || has_windows_drive_prefix(word)
}

fn cwd_scope_path_candidate(word: &str) -> &str {
    word.trim_matches(['\'', '"'])
}

fn has_windows_drive_prefix(word: &str) -> bool {
    let bytes = word.as_bytes();
    bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
}

fn shell_like_tokens(command: &str) -> Vec<String> {
    command
        .split([';', '|', '&', '<', '>', '(', ')', '`'])
        .map(|token| token.trim_matches(['\'', '"', ',', ' ', '\t']))
        .filter(|token| !token.is_empty())
        .map(ToString::to_string)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::RefCell, rc::Rc};

    const FAKE_INVOCATIONS: [ShellInvocation; 2] = [
        ShellInvocation {
            program: "first-shell",
            args: &["-first"],
        },
        ShellInvocation {
            program: "second-shell",
            args: &["-second"],
        },
    ];

    #[test]
    fn shell_fallback_attempts_next_candidate_on_not_found() {
        let attempts = Rc::new(RefCell::new(Vec::new()));
        let attempts_for_spawn = Rc::clone(&attempts);
        let result = try_shell_invocations(&FAKE_INVOCATIONS, move |invocation| {
            attempts_for_spawn.borrow_mut().push(invocation.program);
            if invocation.program == "first-shell" {
                Err(io::Error::new(io::ErrorKind::NotFound, "missing first"))
            } else {
                Ok(invocation.program)
            }
        })
        .unwrap();

        assert_eq!(result, "second-shell");
        assert_eq!(&*attempts.borrow(), &["first-shell", "second-shell"]);
    }

    #[test]
    fn shell_fallback_stops_on_non_not_found_error() {
        let attempts = Rc::new(RefCell::new(Vec::new()));
        let attempts_for_spawn = Rc::clone(&attempts);
        let error = try_shell_invocations(&FAKE_INVOCATIONS, move |invocation| {
            attempts_for_spawn.borrow_mut().push(invocation.program);
            Err::<(), _>(io::Error::new(io::ErrorKind::PermissionDenied, "denied"))
        })
        .unwrap_err();

        assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
        assert_eq!(&*attempts.borrow(), &["first-shell"]);
    }

    #[test]
    fn shell_fallback_returns_final_not_found_error() {
        let error = try_shell_invocations(&FAKE_INVOCATIONS, |invocation| {
            Err::<(), _>(io::Error::new(
                io::ErrorKind::NotFound,
                format!("{} missing", invocation.program),
            ))
        })
        .unwrap_err();

        assert_eq!(error.kind(), io::ErrorKind::NotFound);
        assert_eq!(error.to_string(), "second-shell missing");
    }

    #[test]
    fn cwd_scope_preflight_detects_windows_parent_directory_components() {
        for word in ["..\\outside", "foo\\..\\bar", "foo/..\\bar", "foo\\../bar"] {
            assert!(
                has_parent_directory_component(word),
                "accepted parent-directory component in {word}"
            );
        }
    }

    #[test]
    fn cwd_scope_preflight_detects_windows_absolute_and_drive_paths() {
        for word in [
            "C:\\Windows\\win.ini",
            "c:relative\\path",
            "\\Windows\\win.ini",
            "\\\\server\\share\\secret.txt",
        ] {
            assert!(
                is_absolute_or_drive_qualified_path(word),
                "accepted Windows absolute or drive-qualified path {word}"
            );
        }
    }

    #[test]
    fn cwd_scope_preflight_detects_quoted_windows_escape_paths() {
        for word in [
            "\"C:\\Windows\\win.ini\"",
            "'C:\\Windows\\win.ini'",
            "'..\\secret'",
            "\"..\\secret\"",
            "\"\\Windows\\win.ini\"",
            "\"\\\\server\\share\\secret.txt\"",
        ] {
            assert!(
                has_parent_directory_component(word) || is_absolute_or_drive_qualified_path(word),
                "accepted quoted Windows cwd escape path {word}"
            );
        }
    }

    #[test]
    fn cwd_scope_preflight_allows_plain_windows_relative_path() {
        assert!(!has_parent_directory_component("foo\\bar\\baz.txt"));
        assert!(!is_absolute_or_drive_qualified_path("foo\\bar\\baz.txt"));
    }

    #[cfg(unix)]
    #[test]
    fn unix_shell_invocation_uses_bash_lc() {
        assert_eq!(
            shell_invocations(),
            &[ShellInvocation {
                program: "/bin/bash",
                args: &["-lc"],
            }]
        );
    }

    #[cfg(windows)]
    #[test]
    fn windows_shell_invocations_prefer_pwsh_then_windows_powershell() {
        assert_eq!(
            shell_invocations(),
            &[
                ShellInvocation {
                    program: "pwsh",
                    args: &["-NoProfile", "-NonInteractive", "-Command"],
                },
                ShellInvocation {
                    program: "powershell.exe",
                    args: &["-NoProfile", "-NonInteractive", "-Command"],
                },
            ]
        );
    }
}
