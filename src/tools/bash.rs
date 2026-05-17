use super::{args::BashArgs, process::terminate_child_tree, ToolResult, ToolRuntime};
use serde_json::json;
use std::{
    process::{Command, Stdio},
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
        let start = Instant::now();
        let timed_out = loop {
            if child.try_wait()?.is_some() {
                break false;
            }
            if start.elapsed() >= timeout {
                terminate_child_tree(&mut child)?;
                break true;
            }
            thread::sleep(Duration::from_millis(20));
        };
        let output = child.wait_with_output()?;
        let stdout = String::from_utf8_lossy(&output.stdout).to_string();
        let stderr = String::from_utf8_lossy(&output.stderr).to_string();
        let exit_code = if timed_out {
            None
        } else {
            output.status.code()
        };
        Ok(ToolResult {
            tool_name: "bash".to_string(),
            success: output.status.success() && !timed_out,
            content: format!("stdout:\n{stdout}\nstderr:\n{stderr}"),
            metadata: json!({"exit_code": exit_code, "timed_out": timed_out, "stdout": stdout, "stderr": stderr}),
        })
    }

    pub(super) fn preflight_bash_cwd_scope(&self, command: &str) -> anyhow::Result<()> {
        // Conservative MVP preflight, not a complete shell sandbox. Deny shell expansion
        // and path escape forms before execution until an OS-level sandbox is available.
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
