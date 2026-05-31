use super::{
    ToolResult, ToolResultDisplay, ToolRuntime,
    args::{BASH_STDERR_MAX_BYTES, BASH_STDOUT_MAX_BYTES, BashArgs},
    contract::{metadata_key as meta, tool_name},
    process::{
        CleanupOutcome, combine_cleanup_warning, recv_pipe_reader_with_timeout,
        spawn_bounded_pipe_reader, terminate_child_tree_and_wait,
    },
};
use crate::shell::runtime::{self, ShellStdin};
use serde_json::json;
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

impl ToolRuntime {
    pub(super) fn bash(&self, args: BashArgs) -> anyhow::Result<ToolResult> {
        args.validate()?;
        let command = args
            .effective_command()
            .expect("validated command")
            .to_string();
        runtime::preflight_bash_cwd_scope(
            &command,
            self.bash_absolute_paths,
            self.bash_shell_expansion,
        )?;
        let timeout = Duration::from_secs(args.timeout.unwrap_or(30));
        let mut child = runtime::spawn_platform_shell(&command, &self.cwd, ShellStdin::Null)?;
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
        let stdout_receiver = spawn_bounded_pipe_reader(
            stdout_pipe,
            BASH_STDOUT_MAX_BYTES,
            stdout_truncated_for_reader,
        );
        let stderr_truncated = Arc::new(AtomicBool::new(false));
        let stderr_truncated_for_reader = Arc::clone(&stderr_truncated);
        let stderr_receiver = spawn_bounded_pipe_reader(
            stderr_pipe,
            BASH_STDERR_MAX_BYTES,
            stderr_truncated_for_reader,
        );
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
        let (stdout, stdout_reader_timed_out) = recv_pipe_reader_with_timeout(&stdout_receiver);
        let (stderr, stderr_reader_timed_out) = recv_pipe_reader_with_timeout(&stderr_receiver);
        let mut reader_warnings = Vec::new();
        if stdout_reader_timed_out {
            reader_warnings.push("stdout reader still blocked after cleanup");
        }
        if stderr_reader_timed_out {
            reader_warnings.push("stderr reader still blocked after cleanup");
        }
        let cleanup_warning =
            combine_cleanup_warning(cleanup.cleanup_warning.as_deref(), &reader_warnings);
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
        if let Some(cleanup_warning) = &cleanup_warning {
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
                && cleanup_warning.is_none(),
            content,
            metadata: json!({(meta::EXIT_CODE): exit_code, (meta::TIMED_OUT): timed_out, (meta::STDOUT): stdout, (meta::STDERR): stderr, (meta::STDOUT_TRUNCATED): stdout_truncated, (meta::STDERR_TRUNCATED): stderr_truncated, (meta::STDOUT_LIMIT_BYTES): BASH_STDOUT_MAX_BYTES, (meta::STDERR_LIMIT_BYTES): BASH_STDERR_MAX_BYTES, (meta::CLEANUP_WARNING): cleanup_warning}),
            display: ToolResultDisplay::default(),
        })
    }
}

#[cfg(test)]
mod tests {
    use crate::tools::{BashToolSettings, ToolRuntime, ToolSettings};

    #[test]
    fn bash_allows_shell_expansion_by_default() {
        let temp = tempfile::TempDir::new().unwrap();
        let runtime = ToolRuntime::new_with_settings(temp.path(), ToolSettings::default()).unwrap();

        let result = runtime.dispatch("bash", serde_json::json!({"command":"echo $PWD"}));

        assert!(result.success, "{}", result.content);
    }

    #[test]
    fn bash_rejects_shell_expansion_when_disabled() {
        let temp = tempfile::TempDir::new().unwrap();
        let runtime = ToolRuntime::new_with_settings(
            temp.path(),
            ToolSettings {
                bash: BashToolSettings {
                    shell_expansion: false,
                    ..BashToolSettings::default()
                },
                ..ToolSettings::default()
            },
        )
        .unwrap();

        let result = runtime.dispatch("bash", serde_json::json!({"command":"echo $PWD"}));

        assert!(!result.success);
        assert!(
            result.content.contains("tools.bash.shell_expansion"),
            "{}",
            result.content
        );
    }

    #[test]
    fn bash_shared_preflight_uses_absolute_path_setting() {
        let temp = tempfile::TempDir::new().unwrap();
        let runtime = ToolRuntime::new_with_settings(
            temp.path(),
            ToolSettings {
                bash: BashToolSettings {
                    absolute_paths: false,
                    ..BashToolSettings::default()
                },
                ..ToolSettings::default()
            },
        )
        .unwrap();

        let result = runtime.dispatch(
            "bash",
            serde_json::json!({"command":"cat /tmp/magi-code-marker"}),
        );
        assert!(!result.success);
        assert!(
            result.content.contains("tools.bash.absolute_paths"),
            "{}",
            result.content
        );
    }
}
