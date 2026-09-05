use super::{
    ToolResult, ToolResultDisplay, ToolRuntime,
    args::{
        AST_GREP_DEFAULT_LIMIT, AST_GREP_STDERR_MAX_BYTES, AST_GREP_STDOUT_MAX_BYTES, AstGrepArgs,
        AstGrepOperation,
    },
    contract::{metadata_key as meta, tool_name},
    fs::ExistingPathPolicy,
    process::{BoundedChildProcessLimits, run_bounded_child_process},
    workspace::WorkspaceWalkOptions,
};
use crate::{
    cancellation::AgentCancellation,
    process_environment::{self, SubprocessEnvProfile},
};
use serde_json::json;
use std::{
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

#[cfg(unix)]
use std::os::unix::process::CommandExt;

const AST_GREP_TIMEOUT: Duration = Duration::from_secs(30);

mod outline;
const AST_GREP_MAX_BATCH_ARG_BYTES: usize = 24 * 1024;

const AST_GREP_MISSING: &str = "ast-grep is not installed. Install with: brew install ast-grep | cargo install ast-grep --locked | npm install --global @ast-grep/cli";

fn path_arg_bytes(path: &Path) -> usize {
    path.as_os_str().as_encoded_bytes().len() + 1
}

fn batch_would_overflow(current_bytes: usize, path: &Path) -> bool {
    current_bytes > 0
        && path_arg_bytes(path) > AST_GREP_MAX_BATCH_ARG_BYTES.saturating_sub(current_bytes)
}

#[cfg(test)]
mod batch_tests {
    use super::*;

    #[test]
    fn argument_budget_starts_new_batch_before_overflow() {
        let first = PathBuf::from("a".repeat(AST_GREP_MAX_BATCH_ARG_BYTES / 2));
        let second = PathBuf::from("b".repeat(AST_GREP_MAX_BATCH_ARG_BYTES / 2));
        assert!(!batch_would_overflow(0, &first));
        assert!(batch_would_overflow(path_arg_bytes(&first), &second));
    }

    #[test]
    fn oversized_single_path_still_makes_progress() {
        let path = PathBuf::from("x".repeat(AST_GREP_MAX_BATCH_ARG_BYTES + 1));
        assert!(!batch_would_overflow(0, &path));
    }
}

#[derive(Default)]
struct AstGrepRunState {
    stdout: String,
    stderr: String,
    exit_code: i32,
    timed_out: bool,
    cleanup_warning: Option<String>,
    stdout_truncated: bool,
    stderr_truncated: bool,
    missing_binary: bool,
    workset_truncated: bool,
    stdout_bytes: usize,
    outline_error: Option<String>,
}

struct AstGrepBatchContext<'a> {
    runtime: &'a ToolRuntime,
    bin: &'a Path,
    args: &'a AstGrepArgs,
    cancellation: &'a AgentCancellation,
    started: Instant,
    limit: usize,
    timeout: Duration,
    outline_config: Option<PathBuf>,
}

fn run_ast_grep_batch(
    context: &AstGrepBatchContext<'_>,
    batch: &[PathBuf],
    state: &mut AstGrepRunState,
) -> anyhow::Result<bool> {
    context.cancellation.check()?;
    let remaining = context.timeout.saturating_sub(context.started.elapsed());
    if remaining.is_zero() {
        state.exit_code = -1;
        state.timed_out = true;
        return Ok(false);
    }

    let mut command = Command::new(context.bin);
    if context.args.operation == AstGrepOperation::Outline {
        outline::configure_command(
            &mut command,
            context.args,
            context.outline_config.as_deref(),
        );
    } else {
        command
            .arg("run")
            .arg("--pattern")
            .arg(context.args.pattern.as_deref().unwrap_or_default())
            .arg("--heading=never");
        if let Some(rewrite) = &context.args.rewrite {
            command.arg("--rewrite").arg(rewrite);
        }
    }
    if let Some(lang) = &context.args.language {
        command.arg("--lang").arg(lang);
    }
    command.arg("--");
    for path in batch {
        command.arg(path);
    }
    command
        .current_dir(&context.runtime.cwd)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    process_environment::apply_profile(&mut command, SubprocessEnvProfile::AstGrep);
    #[cfg(unix)]
    command.process_group(0);
    let child = match command.spawn() {
        Ok(child) => child,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            state.missing_binary = true;
            return Ok(false);
        }
        Err(error) => return Err(error.into()),
    };
    let output = run_bounded_child_process(
        child,
        BoundedChildProcessLimits {
            stdout_max_bytes: AST_GREP_STDOUT_MAX_BYTES.saturating_sub(
                if context.args.operation == AstGrepOperation::Outline {
                    state.stdout_bytes
                } else {
                    state.stdout.len()
                },
            ),
            stderr_max_bytes: AST_GREP_STDERR_MAX_BYTES.saturating_sub(state.stderr.len()),
            timeout: remaining,
            poll_interval: Duration::from_millis(20),
        },
        context.cancellation,
    )?;
    let batch_lines = output.stdout.lines().count();
    state.stdout_bytes = state.stdout_bytes.saturating_add(output.stdout.len());
    if context.args.operation == AstGrepOperation::Outline {
        outline::append_output(
            context,
            batch,
            state,
            &output.stdout,
            output.stdout_truncated || output.timed_out,
        )?;
    } else {
        append_batch_output(&mut state.stdout, &output.stdout);
    }
    append_batch_output(&mut state.stderr, &output.stderr);
    state.stdout_truncated |= output.stdout_truncated;
    state.stderr_truncated |= output.stderr_truncated;
    state.timed_out |= output.timed_out;
    if state.cleanup_warning.is_none() {
        state.cleanup_warning = output.cleanup_warning;
    }
    state.exit_code = output
        .status
        .as_ref()
        .and_then(|status| status.code())
        .unwrap_or(-1);
    if context.args.operation == AstGrepOperation::Search
        && state.exit_code == 1
        && batch_lines == 0
        && !state.stdout.is_empty()
    {
        state.exit_code = 0;
    }
    Ok(!state.timed_out
        && !state.stdout_truncated
        && !state.stderr_truncated
        && state.cleanup_warning.is_none()
        && state.outline_error.is_none()
        && !state.workset_truncated
        && (state.exit_code == 0
            || (context.args.operation == AstGrepOperation::Search
                && state.exit_code == 1
                && batch_lines == 0))
        && state.stdout.lines().count() < context.limit)
}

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
        self.ast_grep_with_bin_timeout(args, bin, cancellation, AST_GREP_TIMEOUT)
    }

    fn ast_grep_with_bin_timeout(
        &self,
        args: AstGrepArgs,
        bin: &Path,
        cancellation: &AgentCancellation,
        timeout: Duration,
    ) -> anyhow::Result<ToolResult> {
        let args = args.validate()?;
        let limit = args.limit.unwrap_or(AST_GREP_DEFAULT_LIMIT);
        let path_arg = args.path.clone().unwrap_or_else(|| ".".to_string());
        let resolved = self.resolve_existing_path(
            &path_arg,
            ExistingPathPolicy::ast_grep(self.ast_grep_absolute_paths),
        )?;
        cancellation.check()?;
        // Never discover project configs: custom grammars/extractors can read outside the approved workset.
        let outline_config = if args.operation == AstGrepOperation::Outline {
            Some(outline::IsolatedConfig::create()?)
        } else {
            None
        };

        let context = AstGrepBatchContext {
            runtime: self,
            bin,
            args: &args,
            cancellation,
            started: Instant::now(),
            limit,
            timeout,
            outline_config: outline_config.as_ref().map(|config| config.path()),
        };
        let mut state = AstGrepRunState {
            exit_code: if args.operation == AstGrepOperation::Outline {
                0
            } else {
                1
            },
            ..Default::default()
        };

        if resolved.is_dir() {
            let mut batch = Vec::new();
            let mut batch_bytes = 0;
            let mut continue_search = true;
            let options = WorkspaceWalkOptions {
                root: &resolved,
                skip_dirs: &[".git"],
                cancel_interval: 32,
            };
            let visitor = |path: PathBuf| {
                if context.started.elapsed() >= context.timeout {
                    state.exit_code = -1;
                    state.timed_out = true;
                    continue_search = false;
                    return Ok(false);
                }
                if batch_would_overflow(batch_bytes, &path) {
                    continue_search = run_ast_grep_batch(&context, &batch, &mut state)?;
                    if !continue_search && state.stdout.lines().count() >= limit {
                        state.workset_truncated = true;
                    }
                    batch.clear();
                    batch_bytes = 0;
                    if !continue_search {
                        return Ok(false);
                    }
                }
                batch_bytes += path_arg_bytes(&path);
                batch.push(path);
                Ok(true)
            };
            if args.operation == AstGrepOperation::Outline {
                let status = self.workspace_walker.visit_sorted_files_with_diagnostics(
                    options,
                    Some(cancellation),
                    visitor,
                )?;
                state.workset_truncated |= status.walk_errors > 0 || status.entries_omitted > 0;
            } else {
                self.workspace_walker
                    .visit_files(options, Some(cancellation), visitor)?;
            }
            if continue_search && !batch.is_empty() {
                run_ast_grep_batch(&context, &batch, &mut state)?;
            } else if batch.is_empty()
                && context.started.elapsed() >= context.timeout
                && !state.timed_out
            {
                state.exit_code = -1;
                state.timed_out = true;
            }
        } else {
            run_ast_grep_batch(&context, &[resolved], &mut state)?;
        }

        if state.missing_binary {
            return Ok(ast_grep_failure_result(AST_GREP_MISSING));
        }
        if args.operation == AstGrepOperation::Outline {
            return Ok(outline::result(&state, &args));
        }
        Ok(ast_grep_result(
            AstGrepResultInput {
                stdout: &state.stdout,
                stderr: &state.stderr,
                exit_code: state.exit_code,
                timed_out: state.timed_out,
                stdout_truncated: state.stdout_truncated,
                stderr_truncated: state.stderr_truncated,
                cleanup_warning: state.cleanup_warning,
                workset_truncated: state.workset_truncated,
            },
            &args,
            limit,
        ))
    }
}

fn append_batch_output(aggregate: &mut String, batch: &str) {
    if aggregate.is_empty() || batch.is_empty() {
        aggregate.push_str(batch);
    } else {
        if !aggregate.ends_with('\n') {
            aggregate.push('\n');
        }
        aggregate.push_str(batch);
    }
}

#[derive(Default)]
struct AstGrepResultInput<'a> {
    stdout: &'a str,
    stderr: &'a str,
    exit_code: i32,
    timed_out: bool,
    stdout_truncated: bool,
    stderr_truncated: bool,
    workset_truncated: bool,
    cleanup_warning: Option<String>,
}

fn ast_grep_result(input: AstGrepResultInput<'_>, args: &AstGrepArgs, limit: usize) -> ToolResult {
    let AstGrepResultInput {
        stdout,
        stderr,
        exit_code,
        timed_out,
        stdout_truncated,
        stderr_truncated,
        workset_truncated,
        cleanup_warning,
    } = input;
    let no_matches = exit_code == 1 && stdout.trim().is_empty();
    let lines: Vec<&str> = stdout.lines().take(limit).collect();
    let truncated = stdout.lines().count() > lines.len()
        || stdout_truncated
        || stderr_truncated
        || workset_truncated;
    let success = !timed_out && cleanup_warning.is_none() && (exit_code == 0 || no_matches);
    let mut metadata = json!({meta::ENGINE:"ast-grep", meta::EXIT_CODE:exit_code, meta::TIMED_OUT:timed_out, meta::MATCHES_RETURNED:lines.len(), meta::TRUNCATED:truncated, meta::STDOUT_TRUNCATED:stdout_truncated, meta::STDERR_TRUNCATED:stderr_truncated});
    if let Some(lang) = &args.language {
        metadata[meta::LANGUAGE] = json!(lang);
    }
    if args.rewrite.is_some() {
        metadata[meta::REWRITE] = json!(true);
    }
    if let Some(warning) = cleanup_warning {
        metadata[meta::CLEANUP_WARNING] = json!(warning);
    }
    ToolResult {
        tool_name: tool_name::AST_GREP.to_string(),
        success,
        content: if !stderr.is_empty() && !success && !no_matches {
            format!("{stdout}{stderr}")
        } else {
            lines.join("\n")
        },
        metadata,
        display: ToolResultDisplay::default(),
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
    use crate::cancellation::AgentCancellation;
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

    #[cfg(unix)]
    #[test]
    fn ast_grep_respects_absolute_paths_setting() {
        let (temp, runtime) = runtime();
        let outside = TempDir::new().unwrap();
        fs::write(outside.path().join("outside.rs"), "fn outside() {}\n").unwrap();
        let fake = temp.path().join("fake-ast-grep-path-policy");
        fs::write(&fake, "#!/bin/sh\necho match\n").unwrap();
        make_executable(&fake);

        let args = AstGrepArgs {
            pattern: Some("fn $NAME() {}".to_string()),
            language: Some("rust".to_string()),
            path: Some(outside.path().display().to_string()),
            rewrite: None,
            limit: Some(10),
            ..Default::default()
        };
        let allowed = runtime
            .ast_grep_with_bin(args.clone(), &fake, &AgentCancellation::default())
            .unwrap();
        assert!(allowed.success, "{}", allowed.content);

        let mut settings = crate::config::ToolSettings::default();
        settings.ast_grep.absolute_paths = false;
        let restricted = ToolRuntime::new_with_settings(temp.path(), settings).unwrap();
        let error = restricted
            .ast_grep_with_bin(args, &fake, &AgentCancellation::default())
            .unwrap_err()
            .to_string();
        assert!(error.contains("tools.ast_grep.absolute_paths"), "{error}");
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
        fs::write(temp.path().join("visible.rs"), "test").unwrap();
        let result = runtime
            .ast_grep_with_bin(
                AstGrepArgs {
                    pattern: Some("test".to_string()),
                    language: None,
                    path: Some(".".to_string()),
                    rewrite: None,
                    limit: None,
                    ..Default::default()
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
                    pattern: Some("unwrap()".to_string()),
                    language: Some("rust".to_string()),

                    path: Some(".".to_string()),
                    rewrite: None,
                    limit: Some(10),
                    ..Default::default()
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
    fn directory_walk_passes_only_visible_files_after_separator() {
        let (temp, runtime) = runtime();
        fs::write(temp.path().join(".p4ignore"), "ignored.rs\n").unwrap();
        fs::write(temp.path().join("ignored.rs"), "hidden").unwrap();
        fs::write(temp.path().join("visible.rs"), "shown").unwrap();
        let fake = temp.path().join("fake-ast-grep");
        fs::write(
            &fake,
            "#!/bin/sh\nprintf '%s\\n' \"$@\" > \"$0.args\"\necho match\n",
        )
        .unwrap();
        make_executable(&fake);
        let result = runtime
            .ast_grep_with_bin(
                AstGrepArgs {
                    pattern: Some("x".into()),
                    language: None,
                    path: Some(".".into()),
                    rewrite: Some("y".into()),
                    limit: None,
                    ..Default::default()
                },
                &fake,
                &AgentCancellation::default(),
            )
            .unwrap();
        assert!(result.success);
        let argv = fs::read_to_string(format!("{}.args", fake.display())).unwrap();
        assert!(argv.contains("visible.rs"));
        assert!(!argv.contains("ignored.rs"));
        assert!(argv.contains("--rewrite"));
    }

    #[cfg(unix)]
    #[test]
    fn exact_limit_stops_before_later_argument_batch() {
        let (temp, runtime) = runtime();
        for index in 0..140 {
            fs::write(
                temp.path()
                    .join(format!("{index:03}-{}.rs", "x".repeat(190))),
                "match",
            )
            .unwrap();
        }
        let fake = temp.path().join("fake-ast-grep");
        fs::write(&fake, "#!/bin/sh\necho call >> \"$0.calls\"\necho match\n").unwrap();
        make_executable(&fake);

        let result = runtime
            .ast_grep_with_bin(
                AstGrepArgs {
                    pattern: Some("match".into()),
                    language: None,
                    path: Some(".".into()),
                    rewrite: None,
                    limit: Some(1),
                    ..Default::default()
                },
                &fake,
                &AgentCancellation::default(),
            )
            .unwrap();

        assert!(result.success, "{}", result.content);
        assert_eq!(result.metadata[meta::MATCHES_RETURNED], 1);
        assert_eq!(result.metadata[meta::TRUNCATED], true);
        let calls = fs::read_to_string(format!("{}.calls", fake.display())).unwrap();
        assert_eq!(calls.lines().count(), 1);
    }

    #[test]
    fn empty_directory_workset_is_successful_no_match() {
        let (_temp, runtime) = runtime();
        let result = runtime.dispatch("ast_grep", json!({"pattern": "x"}));
        assert!(result.success);
        assert_eq!(result.content, "");
        assert_eq!(result.metadata[meta::MATCHES_RETURNED], 0);
    }

    #[cfg(unix)]
    #[test]
    fn fake_binary_does_not_inherit_credential_env() {
        let (temp, runtime) = runtime();
        let fake = temp.path().join("fake-ast-grep-env");
        fs::write(
            &fake,
            "#!/bin/sh\nprintf '%s' \"$MAGI_CODE_TEST_ENV_PROBE_AST\"\n",
        )
        .unwrap();
        make_executable(&fake);
        let key = "MAGI_CODE_TEST_ENV_PROBE_AST";
        let env = crate::test_support::env::env_lock();
        let _saved_env = env.save(key);
        env.set_var(key, "leaked");

        let result = runtime
            .ast_grep_with_bin(
                AstGrepArgs {
                    pattern: Some("test".to_string()),
                    language: None,
                    path: Some(".".to_string()),
                    rewrite: None,
                    limit: None,
                    ..Default::default()
                },
                &fake,
                &AgentCancellation::default(),
            )
            .unwrap();

        assert!(result.success, "{}", result.content);
        assert_eq!(result.content, "");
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
                    pattern: Some("nomatch".to_string()),
                    language: None,
                    path: Some(".".to_string()),
                    rewrite: None,
                    limit: None,
                    ..Default::default()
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
                    pattern: Some("match".to_string()),
                    language: None,
                    path: Some(".".to_string()),
                    rewrite: None,
                    limit: Some(3),
                    ..Default::default()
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
            .ast_grep_with_bin_timeout(
                AstGrepArgs {
                    pattern: Some("match".to_string()),
                    language: None,
                    path: Some(".".to_string()),
                    rewrite: None,
                    limit: None,
                    ..Default::default()
                },
                &fake,
                &AgentCancellation::default(),
                Duration::from_millis(100),
            )
            .unwrap();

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
                pattern: Some("match".to_string()),
                language: None,
                path: Some(".".to_string()),
                rewrite: None,
                limit: None,
                ..Default::default()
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
                    pattern: Some("test".to_string()),
                    language: None,
                    path: Some(".".to_string()),
                    rewrite: None,
                    limit: None,
                    ..Default::default()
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
        assert_eq!(params["required"], json!([]));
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

    fn outline_file(path: &str, count: usize) -> serde_json::Value {
        let member = json!({"name":"run", "symbolType":"method", "signature":"fn run()", "astKind":"function_item", "isPublic":false,
            "range":{"start":{"line":2,"column":4},"end":{"line":3,"column":5}}});
        let items: Vec<_> = (0..count).map(|index| json!({
            "name":format!("Internal{index}"), "symbolType":"struct", "signature":"struct Internal", "astKind":"struct_item",
            "isImport":false, "isExported":false,
            "range":{"start":{"line":0,"column":0},"end":{"line":4,"column":1}},
            "members":[member.clone()]
        })).collect();
        json!({"path":path,"language":"Rust","items":items})
    }

    #[cfg(unix)]
    fn outline_fake(temp: &TempDir, output: &str, ending: &str) -> PathBuf {
        fs::write(temp.path().join("visible.rs"), "struct Internal;\n").unwrap();
        fs::write(temp.path().join(".outline-response"), output).unwrap();
        let fake = temp.path().join("fake-outline");
        fs::write(
            &fake,
            format!(
                "#!/bin/sh\nprintf '%s\\n' \"$@\" > \"$0.args\"\ncat .outline-response\n{ending}\n"
            ),
        )
        .unwrap();
        make_executable(&fake);
        fake
    }

    fn outline_args() -> AstGrepArgs {
        AstGrepArgs {
            operation: AstGrepOperation::Outline,
            path: Some("visible.rs".into()),
            ..Default::default()
        }
    }

    #[cfg(unix)]
    #[test]
    fn outline_returns_complete_internal_symbols_and_isolates_config() {
        let (temp, runtime) = runtime();
        fs::write(
            temp.path().join("sgconfig.yml"),
            "customLanguages: deliberately invalid",
        )
        .unwrap();
        let fake = outline_fake(&temp, &outline_file("visible.rs", 2).to_string(), "exit 0");
        let result = runtime
            .ast_grep_with_bin(outline_args(), &fake, &AgentCancellation::default())
            .unwrap();
        assert!(result.success, "{}", result.content);
        let entries: Vec<serde_json::Value> = result
            .content
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0]["item"]["name"], "Internal0");
        assert_eq!(
            entries[0]["item"]["range"]["start"],
            json!({"line":1,"column":1})
        );
        assert_eq!(
            entries[0]["item"]["members"][0]["range"]["start"],
            json!({"line":3,"column":5})
        );
        assert_eq!(entries[0]["item"]["members"][0]["isPublic"], false);
        assert_eq!(result.metadata["partial"], false);
        let argv = fs::read_to_string(format!("{}.args", fake.display())).unwrap();
        assert!(
            argv.starts_with(
                "outline\n--json=stream\n--items\nstructure\n--view\ndigest\n--config\n"
            ),
            "{argv}"
        );
        let config = argv
            .lines()
            .skip_while(|line| *line != "--config")
            .nth(1)
            .unwrap();
        assert!(
            !Path::new(config).exists(),
            "temporary config must be removed"
        );
        assert_ne!(Path::new(config), temp.path().join("sgconfig.yml"));
    }

    #[cfg(unix)]
    #[test]
    fn outline_directory_traversal_omissions_keep_symbols_but_report_partial() {
        for (walk_errors, entries_omitted, partial) in [(0, 0, false), (1, 1, true), (0, 1, true)] {
            let (temp, mut runtime) = runtime();
            runtime.workspace_walker =
                super::super::workspace::WorkspaceWalker::with_forced_diagnostics(
                    walk_errors,
                    entries_omitted,
                )
                .into();
            let fake = outline_fake(&temp, &outline_file("visible.rs", 1).to_string(), "exit 0");
            let result = runtime
                .ast_grep_with_bin(
                    AstGrepArgs {
                        path: Some(".".into()),
                        ..outline_args()
                    },
                    &fake,
                    &AgentCancellation::default(),
                )
                .unwrap();
            assert!(result.success, "{}", result.content);
            let entry: serde_json::Value = serde_json::from_str(&result.content).unwrap();
            assert_eq!(entry["item"]["name"], "Internal0");
            assert_eq!(result.metadata["symbols_returned"], 1);
            assert_eq!(result.metadata["partial"], partial);
            assert_eq!(result.metadata["truncated"], partial);
            assert_eq!(result.metadata["workset_truncated"], partial);
        }
    }

    #[cfg(unix)]
    #[test]
    fn outline_empty_and_entry_limits() {
        for (count, limit, returned, partial) in
            [(0, 1, 0, false), (1, 1, 1, false), (3, 1, 1, true)]
        {
            let (temp, runtime) = runtime();
            let fake = outline_fake(
                &temp,
                &outline_file("visible.rs", count).to_string(),
                "exit 0",
            );
            let args = AstGrepArgs {
                limit: Some(limit),
                ..outline_args()
            };
            let result = runtime
                .ast_grep_with_bin(args, &fake, &AgentCancellation::default())
                .unwrap();
            assert!(result.success, "{}", result.content);
            assert_eq!(result.metadata["symbols_returned"], returned);
            assert_eq!(result.metadata["partial"], partial);
            for line in result.content.lines() {
                let entry: serde_json::Value = serde_json::from_str(line).unwrap();
                assert_eq!(entry["item"]["members"].as_array().unwrap().len(), 1);
            }
        }
    }

    #[cfg(unix)]
    #[test]
    fn outline_truncated_file_json_keeps_only_complete_previous_files() {
        let (temp, runtime) = runtime();
        let output = format!(
            "{}\n{{\"path\":\"visible.rs\",\"padding\":\"{}",
            outline_file("visible.rs", 1),
            "x".repeat(AST_GREP_STDOUT_MAX_BYTES)
        );
        // Keep the process alive so hitting the byte cap deterministically exercises forced cleanup.
        let fake = outline_fake(&temp, &output, "sleep 60");
        let result = runtime
            .ast_grep_with_bin(outline_args(), &fake, &AgentCancellation::default())
            .unwrap();
        assert!(
            !result.success,
            "a process killed at the byte cap remains a partial failure"
        );
        assert_eq!(result.metadata["symbols_returned"], 1);
        assert_eq!(result.metadata["partial"], true);
        assert_eq!(result.metadata[meta::STDOUT_TRUNCATED], true);
        let entry: serde_json::Value = serde_json::from_str(&result.content).unwrap();
        assert_eq!(entry["item"]["name"], "Internal0");
        assert!(!result.content.contains("padding"));
    }

    #[cfg(unix)]
    #[test]
    fn outline_rejects_malformed_json_unapproved_paths_and_invalid_ranges() {
        let mut invalid_range = outline_file("visible.rs", 1);
        invalid_range["items"][0]["range"]["start"]["line"] = json!(99);
        for output in [
            "{malformed-secret".into(),
            outline_file("../outside.rs", 1).to_string(),
            invalid_range.to_string(),
        ] {
            let (temp, runtime) = runtime();
            let fake = outline_fake(&temp, &output, "exit 0");
            let result = runtime
                .ast_grep_with_bin(outline_args(), &fake, &AgentCancellation::default())
                .unwrap();
            assert!(!result.success);
            assert_eq!(result.metadata["symbols_returned"], 0);
            assert_eq!(result.metadata["partial"], true);
            assert!(!result.content.contains("malformed-secret"));
            assert!(!result.content.contains("Internal0"));
        }
    }

    #[test]
    fn outline_operation_validation() {
        let (_temp, runtime) = runtime();
        for args in [
            json!({}),
            json!({"operation":"unknown"}),
            json!({"operation":"outline","pattern":"x"}),
            json!({"operation":"outline","rewrite":""}),
            json!({"pattern":"x","items":"structure"}),
            json!({"pattern":"x","pub_members":false}),
            json!({"operation":"outline","items":"auto"}),
            json!({"operation":"outline","view":"auto"}),
            json!({"operation":"outline","name":"["}),
            json!({"operation":"outline","symbol_type":""}),
            json!({"operation":"outline","name":"x".repeat(513)}),
        ] {
            let result = runtime.dispatch("ast_grep", args.clone());
            assert!(!result.success, "accepted {args}");
        }
        let result = runtime.dispatch("ast_grep", json!({"operation":"outline"}));
        assert!(result.success, "{}", result.content);
        assert_eq!(result.metadata["symbols_returned"], 0);
    }

    #[cfg(unix)]
    #[test]
    fn outline_options_and_cli_errors() {
        let (temp, runtime) = runtime();
        let fake = outline_fake(
            &temp,
            "",
            "echo \"error: unrecognized subcommand 'outline'\" >&2\nexit 2",
        );
        let args = AstGrepArgs {
            items: Some("all".into()),
            view: Some("expanded".into()),
            name: Some("Internal.*".into()),
            symbol_type: Some("struct,enum".into()),
            pub_members: Some(true),
            language: Some("rust".into()),
            ..outline_args()
        };
        let result = runtime
            .ast_grep_with_bin(args, &fake, &AgentCancellation::default())
            .unwrap();
        assert!(!result.success);
        assert!(result.content.contains("Update ast-grep"));
        let argv = fs::read_to_string(format!("{}.args", fake.display())).unwrap();
        for option in [
            "--items\nall",
            "--view\nexpanded",
            "--match\nInternal.*",
            "--type\nstruct,enum",
            "--pub-members",
            "--lang\nrust",
            "--\n",
        ] {
            assert!(argv.contains(option), "missing {option}: {argv}");
        }
        for ending in ["echo 'parse failed' >&2\nexit 2", "exit 1"] {
            let fake = outline_fake(&temp, "", ending);
            let result = runtime
                .ast_grep_with_bin(outline_args(), &fake, &AgentCancellation::default())
                .unwrap();
            assert!(!result.success, "outline exit 1 is not search no-match");
        }
    }

    #[cfg(unix)]
    #[test]
    fn outline_timeout_and_cancellation() {
        let (temp, runtime) = runtime();
        let fake = outline_fake(&temp, "{\"path\":", "sleep 60");
        let result = runtime
            .ast_grep_with_bin_timeout(
                outline_args(),
                &fake,
                &AgentCancellation::default(),
                Duration::from_millis(100),
            )
            .unwrap();
        assert!(!result.success);
        assert!(result.content.is_empty());
        assert_eq!(result.metadata[meta::TIMED_OUT], true);
        assert_eq!(result.metadata["partial"], true);
        let flag = Arc::new(AtomicBool::new(false));
        let cancellation = AgentCancellation::new(Arc::clone(&flag));
        let worker = thread::spawn(move || {
            thread::sleep(Duration::from_millis(100));
            flag.store(true, Ordering::SeqCst);
        });
        let error = runtime
            .ast_grep_with_bin(outline_args(), &fake, &cancellation)
            .unwrap_err();
        worker.join().unwrap();
        assert!(error.to_string().contains("prompt canceled"));
    }

    #[cfg(unix)]
    #[test]
    fn outline_directory_limit_stops_before_later_batches() {
        let (temp, runtime) = runtime();
        for index in 0..140 {
            fs::write(
                temp.path()
                    .join(format!("{index:03}-{}.rs", "x".repeat(190))),
                "struct Internal;",
            )
            .unwrap();
        }
        fs::write(temp.path().join(".p4ignore"), "ignored.rs\n").unwrap();
        fs::write(temp.path().join("ignored.rs"), "struct Ignored;").unwrap();
        let fake = temp.path().join("fake-outline");
        fs::write(&fake, format!("#!/bin/sh\necho call >> \"$0.calls\"\nprintf '%s\\n' \"$@\" > \"$0.args\"\nwhile [ \"$1\" != -- ]; do shift; done\nshift\nprintf '{}\\n' \"$1\"\n", outline_file("%s", 1))).unwrap();
        make_executable(&fake);
        let args = AstGrepArgs {
            path: Some(".".into()),
            limit: Some(1),
            ..outline_args()
        };
        let result = runtime
            .ast_grep_with_bin(args, &fake, &AgentCancellation::default())
            .unwrap();
        assert!(result.success, "{}", result.content);
        assert_eq!(result.metadata["symbols_returned"], 1);
        assert_eq!(result.metadata["partial"], true);
        assert_eq!(
            fs::read_to_string(format!("{}.calls", fake.display()))
                .unwrap()
                .lines()
                .count(),
            1
        );
        assert!(
            !fs::read_to_string(format!("{}.args", fake.display()))
                .unwrap()
                .contains("ignored.rs")
        );
    }

    #[cfg(unix)]
    #[test]
    fn outline_expanded_output_budget_keeps_entries_whole() {
        let (temp, runtime) = runtime();
        let mut file = outline_file("visible.rs", 3);
        // Repeated per-entry file metadata can make returned output larger than subprocess output.
        file["language"] = json!("x".repeat(24_000));
        let fake = outline_fake(&temp, &file.to_string(), "exit 0");
        let result = runtime
            .ast_grep_with_bin(outline_args(), &fake, &AgentCancellation::default())
            .unwrap();
        assert!(result.success, "{}", result.content);
        assert_eq!(result.metadata["symbols_returned"], 2);
        assert_eq!(result.metadata["partial"], true);
        assert_eq!(result.metadata[meta::STDOUT_TRUNCATED], false);
        assert!(result.content.len() <= AST_GREP_STDOUT_MAX_BYTES);
        for line in result.content.lines() {
            let entry: serde_json::Value = serde_json::from_str(line).unwrap();
            assert_eq!(entry["item"]["members"][0]["name"], "run");
        }
    }

    #[test]
    #[ignore = "requires an installed ast-grep with outline support"]
    fn installed_ast_grep_outline_uses_bundled_rules_and_keeps_internal_symbols() {
        let (temp, runtime) = runtime();
        fs::write(
            temp.path().join("visible.rs"),
            "struct Internal { value: u32 }\nfn helper() {}\n",
        )
        .unwrap();
        fs::write(
            temp.path().join("sgconfig.yml"),
            "invalid: [project config must not be loaded",
        )
        .unwrap();
        for view in ["names", "signatures", "digest", "expanded"] {
            let args = AstGrepArgs {
                view: Some(view.into()),
                language: Some("rust".into()),
                ..outline_args()
            };
            let result = runtime
                .ast_grep(args, &AgentCancellation::default())
                .unwrap();
            assert!(result.success, "{view}: {}", result.content);
            assert_eq!(result.metadata["symbols_returned"], 2, "{view}");
            let entries: Vec<serde_json::Value> = result
                .content
                .lines()
                .map(|line| serde_json::from_str(line).unwrap())
                .collect();
            assert!(
                entries
                    .iter()
                    .any(|entry| entry["item"]["name"] == "Internal")
            );
            assert!(entries.iter().any(|entry| entry["item"]["name"] == "helper"
                && entry["item"]["range"]["start"]["line"] == 2));
            if matches!(view, "digest" | "expanded") {
                let structure = entries
                    .iter()
                    .find(|entry| entry["item"]["name"] == "Internal")
                    .unwrap();
                assert_eq!(structure["item"]["members"][0]["name"], "value");
                assert_eq!(structure["item"]["members"][0]["isPublic"], false);
            }
        }
    }

    #[test]
    fn dispatch_name_resolves_to_capability() {
        assert_eq!(
            crate::tools::ToolCapability::from_dispatch_name("ast_grep"),
            Some(crate::tools::ToolCapability::AstGrep)
        );
    }
}
