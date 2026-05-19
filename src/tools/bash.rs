use super::{
    args::{BashArgs, BASH_STDERR_MAX_BYTES, BASH_STDOUT_MAX_BYTES},
    process::{read_bounded_pipe, terminate_child_tree_and_wait},
    ToolResult, ToolRuntime,
};
use serde_json::json;
use std::{
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    thread,
    time::{Duration, Instant},
};

#[cfg(unix)]
use std::os::unix::process::CommandExt;

impl ToolRuntime {
    pub(super) fn bash(&self, args: BashArgs) -> anyhow::Result<ToolResult> {
        args.validate()?;
        let command = args
            .effective_command()
            .expect("validated command")
            .to_string();
        self.preflight_bash_cwd_scope(&command)?;
        let timeout = Duration::from_secs(args.timeout.unwrap_or(30));
        let mut command_builder = Command::new("/bin/bash");
        command_builder
            .arg("-lc")
            .arg(&command)
            .current_dir(&self.cwd)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(unix)]
        {
            // Put bash in a new process group so timeout cleanup can signal descendants
            // launched by this shell without touching unrelated process groups.
            command_builder.process_group(0);
        }
        let mut child = command_builder.spawn()?;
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
        let status = loop {
            if let Some(status) = child.try_wait()? {
                break Some(status);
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
            status.as_ref().and_then(|status| status.code())
        };
        let mut content = format!("stdout:\n{stdout}\nstderr:\n{stderr}");
        if stdout_truncated || stderr_truncated {
            content.push_str(&format!(
                "\n[output truncated: stdout limit {BASH_STDOUT_MAX_BYTES} bytes, stderr limit {BASH_STDERR_MAX_BYTES} bytes]"
            ));
        }
        Ok(ToolResult {
            tool_name: "bash".to_string(),
            success: status.as_ref().is_some_and(|status| status.success())
                && !timed_out
                && !stdout_truncated
                && !stderr_truncated,
            content,
            metadata: json!({"exit_code": exit_code, "timed_out": timed_out, "stdout": stdout, "stderr": stderr, "stdout_truncated": stdout_truncated, "stderr_truncated": stderr_truncated, "stdout_limit_bytes": BASH_STDOUT_MAX_BYTES, "stderr_limit_bytes": BASH_STDERR_MAX_BYTES}),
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
            if let Some(target) = token.strip_prefix("cd ") {
                if target != "." {
                    anyhow::bail!("bash command rejected by cwd-scope preflight: unsafe cd target");
                }
            }

            for word in token.split_whitespace() {
                if word == ".."
                    || word.starts_with("../")
                    || word.contains("/../")
                    || word.ends_with("/..")
                {
                    anyhow::bail!(
                        "bash command rejected by cwd-scope preflight: parent-directory path component"
                    );
                }
                if word.starts_with('/') {
                    anyhow::bail!("bash command rejected by cwd-scope preflight: absolute path");
                }
            }
        }
        Ok(())
    }
}

fn shell_like_tokens(command: &str) -> Vec<String> {
    command
        .split([';', '|', '&', '<', '>', '(', ')', '`'])
        .map(|token| token.trim_matches(['\'', '"', ',', ' ', '\t']))
        .filter(|token| !token.is_empty())
        .map(ToString::to_string)
        .collect()
}
