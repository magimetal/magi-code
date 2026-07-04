use super::{
    ToolResult, ToolResultDisplay, ToolRuntime,
    args::{
        AST_GREP_DEFAULT_LIMIT, AST_GREP_STDERR_MAX_BYTES, AST_GREP_STDOUT_MAX_BYTES, AstGrepArgs,
    },
    contract::{metadata_key as meta, tool_name},
    fs::ExistingPathPolicy,
    process::{
        CleanupOutcome, combine_cleanup_warning, recv_pipe_reader_with_timeout,
        spawn_bounded_pipe_reader, terminate_child_tree_and_wait,
    },
};
use crate::agent::cancellation::AgentCancellation;
use serde_json::json;
use std::{
    path::Path,
    process::{Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

#[cfg(unix)]
use std::os::unix::process::CommandExt;

const AST_GREP_TIMEOUT: Duration = Duration::from_secs(30);

const AST_GREP_MISSING: &str = "ast-grep is not installed. Install with: brew install ast-grep | cargo install ast-grep --locked | npm install --global @ast-grep/cli";

impl ToolRuntime {
    pub(super) fn ast_grep(
        &self,
        args: AstGrepArgs,
        cancellation: &AgentCancellation,
    ) -> anyhow::Result<ToolResult> {
        self.ast_grep_with_bin(args, Path::new("ast-grep"), cancellation)
    }

    pub(super) fn ast_grep_with_bin(
        &self,
        args: AstGrepArgs,
        bin: &Path,
        cancellation: &AgentCancellation,
    ) -> anyhow::Result<ToolResult> {
        let limit = args.limit.unwrap_or(AST_GREP_DEFAULT_LIMIT);
        let path_arg = args.path.clone().unwrap_or_else(|| ".".to_string());
        let resolved = self.resolve_existing_path(
            &path_arg,
            ExistingPathPolicy::ast_grep(self.ast_grep_absolute_paths),
        )?;
        cancellation.check()?;

        let mut command = Command::new(bin);
        command
            .arg("run")
            .arg("--pattern")
            .arg(&args.pattern)
            .arg("--heading=never");
        if let Some(lang) = &args.language {
            command.arg("--lang").arg(lang);
        }
        if let Some(rewrite) = &args.rewrite {
            command.arg("--rewrite").arg(rewrite);
        }
        command
            .arg("--")
            .arg(&resolved)
            .current_dir(&self.cwd)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(unix)]
        {
            command.process_group(0);
        }

        let mut child = match command.spawn() {
            Ok(child) => child,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(ast_grep_failure_result(AST_GREP_MISSING));
            }
            Err(error) => return Err(error.into()),
        };

        let stdout = child.stdout.take().expect("stdout piped");
        let stderr = child.stderr.take().expect("stderr piped");
        let stdout_truncated = Arc::new(AtomicBool::new(false));
        let stdout_truncated_for_reader = Arc::clone(&stdout_truncated);
        let stdout_receiver = spawn_bounded_pipe_reader(
            stdout,
            AST_GREP_STDOUT_MAX_BYTES,
            stdout_truncated_for_reader,
        );
        let stderr_truncated = Arc::new(AtomicBool::new(false));
        let stderr_truncated_for_reader = Arc::clone(&stderr_truncated);
        let stderr_receiver = spawn_bounded_pipe_reader(
            stderr,
            AST_GREP_STDERR_MAX_BYTES,
            stderr_truncated_for_reader,
        );

        let start = Instant::now();
        let mut timed_out = false;
        let cleanup = loop {
            if cancellation.is_canceled() {
                break terminate_child_tree_and_wait(&mut child)?;
            }
            if let Some(status) = child.try_wait()? {
                break CleanupOutcome::completed(Some(status));
            }
            if stdout_truncated.load(Ordering::Relaxed) || stderr_truncated.load(Ordering::Relaxed)
            {
                break terminate_child_tree_and_wait(&mut child)?;
            }
            if start.elapsed() >= AST_GREP_TIMEOUT {
                timed_out = true;
                break terminate_child_tree_and_wait(&mut child)?;
            }
            thread::sleep(Duration::from_millis(20));
        };

        if cancellation.is_canceled() {
            let _ = terminate_child_tree_and_wait(&mut child);
            cancellation.check()?;
        }

        let stdout_result = recv_pipe_reader_with_timeout(stdout_receiver);
        let stderr_result = recv_pipe_reader_with_timeout(stderr_receiver);
        let stdout = stdout_result.output;
        let stderr = stderr_result.output;

        let mut reader_warnings = Vec::new();
        if stdout_result.timed_out {
            reader_warnings.push("stdout reader still blocked after cleanup");
        }
        if stderr_result.timed_out {
            reader_warnings.push("stderr reader still blocked after cleanup");
        }
        if stdout_result.join_timed_out {
            reader_warnings.push("stdout pipe reader thread did not exit within grace period");
        }
        if stderr_result.join_timed_out {
            reader_warnings.push("stderr pipe reader thread did not exit within grace period");
        }
        let cleanup_warning =
            combine_cleanup_warning(cleanup.cleanup_warning.as_deref(), &reader_warnings);

        let stdout_locally_truncated = stdout_truncated.load(Ordering::Relaxed);
        let stderr_locally_truncated = stderr_truncated.load(Ordering::Relaxed);

        let exit_code = cleanup
            .status
            .as_ref()
            .and_then(|status| status.code())
            .unwrap_or(-1);

        // ast-grep exits 1 for "no matches found" (like rg), which is not an error.
        let no_matches = exit_code == 1 && stdout.trim().is_empty();
        let has_cleanup_warning = cleanup_warning.is_some();

        let lines: Vec<&str> = stdout.lines().take(limit).collect();
        let returned_lines = lines.len();
        let content = lines.join("\n");
        let total_lines = stdout.lines().count();
        let truncated =
            total_lines > returned_lines || stdout_locally_truncated || stderr_locally_truncated;

        let stdout_reader_timed_out = stdout_result.timed_out || stdout_result.join_timed_out;
        let stderr_reader_timed_out = stderr_result.timed_out || stderr_result.join_timed_out;
        let success = !timed_out
            && !stdout_reader_timed_out
            && !stderr_reader_timed_out
            && !has_cleanup_warning
            && !cancellation.is_canceled()
            && (exit_code == 0 || no_matches);

        let mut metadata = json!({
            meta::ENGINE: "ast-grep",
            meta::EXIT_CODE: exit_code,
            meta::TIMED_OUT: timed_out,
            meta::MATCHES_RETURNED: returned_lines,
            meta::TRUNCATED: truncated,
        });
        if let Some(lang) = &args.language {
            metadata[meta::LANGUAGE] = json!(lang);
        }
        if args.rewrite.is_some() {
            metadata[meta::REWRITE] = json!(true);
        }
        metadata[meta::STDOUT_TRUNCATED] = json!(stdout_locally_truncated);
        metadata[meta::STDERR_TRUNCATED] = json!(stderr_locally_truncated);
        if let Some(warning) = &cleanup_warning {
            metadata[meta::CLEANUP_WARNING] = json!(warning);
        }

        let display = ToolResultDisplay::default();

        let final_content = if !stderr.is_empty() && !success && !no_matches {
            format!("{stdout}{stderr}")
        } else {
            content
        };

        Ok(ToolResult {
            tool_name: tool_name::AST_GREP.to_string(),
            success,
            content: final_content,
            metadata,
            display,
        })
    }
}

fn ast_grep_failure_result(message: &str) -> ToolResult {
    ToolResult {
        tool_name: tool_name::AST_GREP.to_string(),
        success: false,
        content: message.to_string(),
        metadata: json!({
            meta::ENGINE: "ast-grep",
        }),
        display: ToolResultDisplay::default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::cancellation::AgentCancellation;
    use serde_json::json;
    use std::{
        fs,
        path::Path,
        sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        },
        thread,
        time::Duration,
    };
    use tempfile::TempDir;

    #[cfg(unix)]
    fn make_executable(path: &Path) {
        use std::os::unix::fs::PermissionsExt;
        let mut permissions = fs::metadata(path).unwrap().permissions();
        permissions.set_mode(0o755);
        fs::set_permissions(path, permissions).unwrap();
    }

    fn runtime() -> (TempDir, ToolRuntime) {
        let temp = TempDir::new().unwrap();
        let runtime = ToolRuntime::new(temp.path()).unwrap();
        (temp, runtime)
    }

    #[test]
    fn rejects_empty_pattern() {
        let (_temp, runtime) = runtime();
        let result = runtime.dispatch("ast_grep", json!({"pattern": "  "}));
        assert!(!result.success);
        assert!(result.content.contains("pattern must not be empty"));
    }

    #[test]
    fn rejects_zero_limit() {
        let (_temp, runtime) = runtime();
        let result = runtime.dispatch("ast_grep", json!({"pattern": "test", "limit": 0}));
        assert!(!result.success);
        assert!(result.content.contains("limit must be at least 1"));
    }

    #[test]
    fn rejects_excessive_limit() {
        let (_temp, runtime) = runtime();
        let result = runtime.dispatch("ast_grep", json!({"pattern": "test", "limit": 501}));
        assert!(!result.success);
        assert!(result.content.contains("limit must be at most"));
    }

    #[test]
    fn rejects_unknown_field() {
        let (_temp, runtime) = runtime();
        let result = runtime.dispatch("ast_grep", json!({"pattern": "test", "bogus": true}));
        assert!(!result.success);
    }

    #[cfg(unix)]
    #[test]
    fn missing_binary_returns_install_message() {
        let (temp, runtime) = runtime();
        let result = runtime
            .ast_grep_with_bin(
                AstGrepArgs {
                    pattern: "test".to_string(),
                    language: None,
                    path: Some(".".to_string()),
                    rewrite: None,
                    limit: None,
                },
                Path::new("/nonexistent/ast-grep-binary-12345"),
                &AgentCancellation::default(),
            )
            .unwrap();
        assert!(!result.success);
        assert!(result.content.contains("ast-grep is not installed"));
        assert_eq!(result.metadata[meta::ENGINE], "ast-grep");
        let _ = temp;
    }

    #[cfg(unix)]
    #[test]
    fn fake_binary_returns_matches() {
        let (temp, runtime) = runtime();
        let fake = temp.path().join("fake-ast-grep");
        fs::write(
            &fake,
            "#!/bin/sh\necho 'src/main.rs:5:unwrap()'\necho 'src/lib.rs:12:unwrap()'\nexit 0\n",
        )
        .unwrap();
        make_executable(&fake);

        let result = runtime
            .ast_grep_with_bin(
                AstGrepArgs {
                    pattern: "unwrap()".to_string(),
                    language: Some("rust".to_string()),
                    path: Some(".".to_string()),
                    rewrite: None,
                    limit: Some(10),
                },
                &fake,
                &AgentCancellation::default(),
            )
            .unwrap();

        assert!(result.success, "{}", result.content);
        assert!(result.content.contains("src/main.rs:5:unwrap()"));
        assert!(result.content.contains("src/lib.rs:12:unwrap()"));
        assert_eq!(result.metadata[meta::ENGINE], "ast-grep");
        assert_eq!(result.metadata[meta::EXIT_CODE], 0);
        assert_eq!(result.metadata[meta::MATCHES_RETURNED], 2);
        assert_eq!(result.metadata[meta::TRUNCATED], false);
        assert_eq!(result.metadata[meta::LANGUAGE], "rust");
    }

    #[cfg(unix)]
    #[test]
    fn no_matches_exit_one_is_success() {
        let (temp, runtime) = runtime();
        let fake = temp.path().join("fake-ast-grep");
        fs::write(&fake, "#!/bin/sh\nexit 1\n").unwrap();
        make_executable(&fake);

        let result = runtime
            .ast_grep_with_bin(
                AstGrepArgs {
                    pattern: "nomatch".to_string(),
                    language: None,
                    path: Some(".".to_string()),
                    rewrite: None,
                    limit: None,
                },
                &fake,
                &AgentCancellation::default(),
            )
            .unwrap();

        assert!(result.success, "no matches should not be failure");
        assert_eq!(result.content, "");
        assert_eq!(result.metadata[meta::EXIT_CODE], 1);
        assert_eq!(result.metadata[meta::MATCHES_RETURNED], 0);
    }

    #[cfg(unix)]
    #[test]
    fn limit_caps_returned_lines_and_sets_truncated() {
        let (temp, runtime) = runtime();
        let fake = temp.path().join("fake-ast-grep");
        let lines: Vec<String> = (0..10).map(|i| format!("file:{i}:match")).collect();
        fs::write(
            &fake,
            format!("#!/bin/sh\necho '{}'\nexit 0\n", lines.join("\\n")),
        )
        .unwrap();
        make_executable(&fake);

        let result = runtime
            .ast_grep_with_bin(
                AstGrepArgs {
                    pattern: "match".to_string(),
                    language: None,
                    path: Some(".".to_string()),
                    rewrite: None,
                    limit: Some(3),
                },
                &fake,
                &AgentCancellation::default(),
            )
            .unwrap();

        assert!(result.success, "{}", result.content);
        assert_eq!(result.metadata[meta::MATCHES_RETURNED], 3);
        assert_eq!(result.metadata[meta::TRUNCATED], true);
    }

    #[cfg(unix)]
    #[test]
    fn timeout_produces_failure() {
        let (temp, runtime) = runtime();
        let fake = temp.path().join("fake-ast-grep-sleep");
        fs::write(&fake, "#!/bin/sh\necho 'match'\nsleep 60\n").unwrap();
        make_executable(&fake);

        let result = runtime
            .ast_grep_with_bin(
                AstGrepArgs {
                    pattern: "match".to_string(),
                    language: None,
                    path: Some(".".to_string()),
                    rewrite: None,
                    limit: None,
                },
                &fake,
                &AgentCancellation::default(),
            )
            .unwrap();

        // Override timeout for test speed by checking we get timed_out metadata
        // Note: this test will take ~30s due to AST_GREP_TIMEOUT
        assert!(!result.success);
        assert_eq!(result.metadata[meta::TIMED_OUT], true);
    }

    #[cfg(unix)]
    #[test]
    fn cancellation_aborts_promptly() {
        let (temp, runtime) = runtime();
        let fake = temp.path().join("fake-ast-grep-sleep");
        fs::write(&fake, "#!/bin/sh\nsleep 60\n").unwrap();
        make_executable(&fake);

        let cancel_flag = Arc::new(AtomicBool::new(false));
        let cancellation = AgentCancellation::new(Arc::clone(&cancel_flag));
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(100));
            cancel_flag.store(true, Ordering::SeqCst);
        });

        let result = runtime.ast_grep_with_bin(
            AstGrepArgs {
                pattern: "match".to_string(),
                language: None,
                path: Some(".".to_string()),
                rewrite: None,
                limit: None,
            },
            &fake,
            &cancellation,
        );

        assert!(result.is_err());
        assert!(result.unwrap_err().to_string().contains("prompt canceled"));
    }

    #[cfg(unix)]
    #[test]
    fn stderr_failure_included_in_content() {
        let (temp, runtime) = runtime();
        let fake = temp.path().join("fake-ast-grep-err");
        fs::write(&fake, "#!/bin/sh\necho 'bad pattern' >&2\nexit 2\n").unwrap();
        make_executable(&fake);

        let result = runtime
            .ast_grep_with_bin(
                AstGrepArgs {
                    pattern: "test".to_string(),
                    language: None,
                    path: Some(".".to_string()),
                    rewrite: None,
                    limit: None,
                },
                &fake,
                &AgentCancellation::default(),
            )
            .unwrap();

        assert!(!result.success);
        assert!(result.content.contains("bad pattern"));
        assert_eq!(result.metadata[meta::EXIT_CODE], 2);
    }

    #[test]
    fn schema_registered_in_provider_definitions() {
        let definitions = crate::tools::capability::mvp_tool_definitions_json();
        let ast_grep = definitions
            .as_array()
            .unwrap()
            .iter()
            .find(|d| d["name"] == "ast_grep")
            .expect("ast_grep definition must exist");
        let params = &ast_grep["parameters"];
        assert_eq!(params["required"], json!(["pattern"]));
        assert_eq!(params["additionalProperties"], false);
        assert!(params["properties"].get("pattern").is_some());
        assert!(params["properties"].get("language").is_some());
        assert!(params["properties"].get("path").is_some());
        assert!(params["properties"].get("rewrite").is_some());
        assert!(params["properties"].get("limit").is_some());
    }

    #[test]
    fn empty_rewrite_ignored_not_error() {
        let (_temp, runtime) = runtime();
        let result = runtime.dispatch("ast_grep", json!({"pattern": "test", "rewrite": "   "}));
        assert!(
            !result.content.contains("rewrite must not be empty"),
            "empty rewrite should be ignored, not error: {}",
            result.content
        );
    }

    #[test]
    fn dispatch_name_resolves_to_capability() {
        assert_eq!(
            crate::tools::ToolCapability::from_dispatch_name("ast_grep"),
            Some(crate::tools::ToolCapability::AstGrep)
        );
    }
}
