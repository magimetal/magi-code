use crate::{
    config::{HookDefinition, HookFailurePolicy, HookPayloadMode, HookSettings},
    output::{is_credential_like_key, redact_sensitive_text},
    providers::ToolCall,
    shell_runtime::{self, ShellStdin},
    tools::{
        ToolResult,
        process::{
            PIPE_READER_JOIN_TIMEOUT, combine_cleanup_warning, recv_pipe_reader_with_timeout,
            recv_thread_completion_with_timeout, spawn_bounded_pipe_reader,
        },
    },
};
use serde_json::{Value, json};
use std::{
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

const HOOK_MAX_STDIN_BYTES: usize = 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum HookPhase {
    Before,
    After,
}

impl HookPhase {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Before => "before_tool",
            Self::After => "after_tool",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum HookFailureCategory {
    Exit,
    Timeout,
    Runner,
    Stdin,
    OutputLimit,
}

impl HookFailureCategory {
    pub(crate) fn as_str(&self) -> &'static str {
        match self {
            Self::Exit => "exit",
            Self::Timeout => "timeout",
            Self::Runner => "runner",
            Self::Stdin => "stdin",
            Self::OutputLimit => "output-limit",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct HookDiagnostic {
    pub(crate) phase: HookPhase,
    pub(crate) tool_name: String,
    pub(crate) label: String,
    pub(crate) category: HookFailureCategory,
    pub(crate) policy: HookFailurePolicy,
    pub(crate) target_ran: bool,
    pub(crate) message: String,
}

impl HookDiagnostic {
    pub(crate) fn sanitized_message(&self) -> String {
        redact_sensitive_text(&self.message)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum HookAction {
    Continue,
    Block(HookDiagnostic),
    Fail(HookDiagnostic),
}

#[derive(Debug, Clone)]
pub(crate) struct HookOutcome {
    pub(crate) action: HookAction,
    pub(crate) diagnostics: Vec<HookDiagnostic>,
}

impl HookOutcome {
    fn continue_with(diagnostics: Vec<HookDiagnostic>) -> Self {
        Self {
            action: HookAction::Continue,
            diagnostics,
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct HookRuntime {
    settings: HookSettings,
    cwd: PathBuf,
    bash_absolute_paths: bool,
}

impl HookRuntime {
    pub(crate) fn new(
        cwd: impl Into<PathBuf>,
        settings: HookSettings,
        bash_absolute_paths: bool,
    ) -> anyhow::Result<Self> {
        let cwd = cwd.into().canonicalize()?;
        Ok(Self {
            settings,
            cwd,
            bash_absolute_paths,
        })
    }

    pub(crate) fn is_inert(&self) -> bool {
        !self.settings.enabled
            || (self.settings.before_tool.is_empty() && self.settings.after_tool.is_empty())
    }

    pub(crate) fn run_before(&self, call: &ToolCall) -> HookOutcome {
        self.run_phase(HookPhase::Before, call, None)
    }

    pub(crate) fn run_after(&self, call: &ToolCall, result: &ToolResult) -> HookOutcome {
        self.run_phase(HookPhase::After, call, Some(result))
    }

    fn run_phase(
        &self,
        phase: HookPhase,
        call: &ToolCall,
        result: Option<&ToolResult>,
    ) -> HookOutcome {
        if self.is_inert() {
            return HookOutcome::continue_with(Vec::new());
        }
        let hooks = match phase {
            HookPhase::Before => &self.settings.before_tool,
            HookPhase::After => &self.settings.after_tool,
        };
        let mut diagnostics = Vec::new();
        for hook in hooks.iter().filter(|hook| hook.matches_tool(&call.name)) {
            let payload = build_payload(&self.cwd, phase, hook, call, result, &self.settings);
            let payload_text = match serde_json::to_string(&payload) {
                Ok(text) => text,
                Err(error) => {
                    let diagnostic = self.diagnostic(
                        phase,
                        call,
                        hook,
                        HookFailureCategory::Runner,
                        result.is_some(),
                        format!("hook payload serialization failed: {error}"),
                    );
                    return self.apply_policy(diagnostic, diagnostics);
                }
            };
            if let Err(error) =
                shell_runtime::preflight_bash_cwd_scope(&hook.command, self.bash_absolute_paths)
            {
                let diagnostic = self.diagnostic(
                    phase,
                    call,
                    hook,
                    HookFailureCategory::Runner,
                    result.is_some(),
                    format!("hook command rejected: {error}"),
                );
                let policy = hook.failure_policy.unwrap_or(self.settings.failure_policy);
                match policy {
                    HookFailurePolicy::Ignore => {}
                    HookFailurePolicy::Warn => diagnostics.push(diagnostic),
                    HookFailurePolicy::Block | HookFailurePolicy::Fail => {
                        return self.apply_policy(diagnostic, diagnostics);
                    }
                }
                continue;
            }
            match self.run_command(&hook.command, &payload_text, hook) {
                Ok(run) if run.success() => {}
                Ok(run) => {
                    let diagnostic = self.diagnostic(
                        phase,
                        call,
                        hook,
                        run.category(),
                        result.is_some(),
                        run.sanitized_summary(),
                    );
                    let policy = hook.failure_policy.unwrap_or(self.settings.failure_policy);
                    match policy {
                        HookFailurePolicy::Ignore => {}
                        HookFailurePolicy::Warn => diagnostics.push(diagnostic),
                        HookFailurePolicy::Block | HookFailurePolicy::Fail => {
                            return self.apply_policy(diagnostic, diagnostics);
                        }
                    }
                }
                Err(error) => {
                    let diagnostic = self.diagnostic(
                        phase,
                        call,
                        hook,
                        HookFailureCategory::Runner,
                        result.is_some(),
                        format!("hook runner failed: {error}"),
                    );
                    let policy = hook.failure_policy.unwrap_or(self.settings.failure_policy);
                    match policy {
                        HookFailurePolicy::Ignore => {}
                        HookFailurePolicy::Warn => diagnostics.push(diagnostic),
                        HookFailurePolicy::Block | HookFailurePolicy::Fail => {
                            return self.apply_policy(diagnostic, diagnostics);
                        }
                    }
                }
            }
        }
        HookOutcome::continue_with(diagnostics)
    }

    fn apply_policy(
        &self,
        diagnostic: HookDiagnostic,
        mut diagnostics: Vec<HookDiagnostic>,
    ) -> HookOutcome {
        match diagnostic.policy {
            HookFailurePolicy::Ignore => HookOutcome::continue_with(diagnostics),
            HookFailurePolicy::Warn => {
                diagnostics.push(diagnostic);
                HookOutcome::continue_with(diagnostics)
            }
            HookFailurePolicy::Block => HookOutcome {
                action: HookAction::Block(diagnostic),
                diagnostics,
            },
            HookFailurePolicy::Fail => HookOutcome {
                action: HookAction::Fail(diagnostic),
                diagnostics,
            },
        }
    }

    fn diagnostic(
        &self,
        phase: HookPhase,
        call: &ToolCall,
        hook: &HookDefinition,
        category: HookFailureCategory,
        target_ran: bool,
        detail: String,
    ) -> HookDiagnostic {
        let policy = hook.failure_policy.unwrap_or(self.settings.failure_policy);
        let label = hook.effective_label();
        HookDiagnostic {
            phase,
            tool_name: call.name.clone(),
            label: label.clone(),
            category: category.clone(),
            policy,
            target_ran,
            message: format!(
                "hook {} for tool '{}' label '{}' failed category={} policy={} target_ran={}: {}",
                phase.as_str(),
                call.name,
                label,
                category.as_str(),
                policy.as_str(),
                target_ran,
                redact_sensitive_text(&detail)
            ),
        }
    }

    fn run_command(
        &self,
        command: &str,
        stdin_json: &str,
        hook: &HookDefinition,
    ) -> anyhow::Result<HookRun> {
        if stdin_json.len() > HOOK_MAX_STDIN_BYTES {
            return Ok(HookRun::stdin_error(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("hook stdin payload exceeds {HOOK_MAX_STDIN_BYTES} bytes"),
            )));
        }
        let timeout = Duration::from_secs(
            hook.timeout_seconds
                .unwrap_or(self.settings.timeout_seconds),
        );
        let stdout_limit = hook
            .stdout_max_bytes
            .unwrap_or(self.settings.stdout_max_bytes);
        let stderr_limit = hook
            .stderr_max_bytes
            .unwrap_or(self.settings.stderr_max_bytes);
        let mut child = shell_runtime::spawn_platform_shell(command, &self.cwd, ShellStdin::Piped)?;
        let stdout_pipe = child
            .stdout
            .take()
            .ok_or_else(|| anyhow::anyhow!("hook stdout pipe unavailable"))?;
        let stderr_pipe = child
            .stderr
            .take()
            .ok_or_else(|| anyhow::anyhow!("hook stderr pipe unavailable"))?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| anyhow::anyhow!("hook stdin pipe unavailable"))?;

        let stdout_truncated = Arc::new(AtomicBool::new(false));
        let stdout_flag = Arc::clone(&stdout_truncated);
        let stdout_receiver = spawn_bounded_pipe_reader(stdout_pipe, stdout_limit, stdout_flag);
        let stderr_truncated = Arc::new(AtomicBool::new(false));
        let stderr_flag = Arc::clone(&stderr_truncated);
        let stderr_receiver = spawn_bounded_pipe_reader(stderr_pipe, stderr_limit, stderr_flag);
        let (stdin_tx, stdin_rx) = mpsc::channel();
        let stdin_payload = stdin_json.as_bytes().to_vec();
        let _ = thread::spawn(move || {
            let mut stdin = stdin;
            let result = stdin.write_all(&stdin_payload).and_then(|_| stdin.flush());
            let _ = stdin_tx.send(result.map_err(|error| error.to_string()));
        });

        let start = Instant::now();
        let mut timed_out = false;
        let mut stdin_done = false;
        let mut stdin_error = None;
        let mut observed_status = None;
        let cleanup = loop {
            if !stdin_done && stdin_error.is_none() {
                match stdin_rx.try_recv() {
                    Ok(Ok(())) => stdin_done = true,
                    Ok(Err(error)) => stdin_error = Some(error),
                    Err(mpsc::TryRecvError::Empty) => {}
                    Err(mpsc::TryRecvError::Disconnected) => {
                        stdin_error = Some("hook stdin writer disconnected".to_string())
                    }
                }
            }
            if stdin_error.is_some() {
                break crate::tools::process::terminate_child_tree_and_wait(&mut child)?;
            }
            if observed_status.is_none() {
                observed_status = child.try_wait()?;
            }
            if observed_status.is_some() && stdin_done {
                break crate::tools::process::CleanupOutcome::completed(observed_status);
            }
            if stdout_truncated.load(Ordering::Relaxed) || stderr_truncated.load(Ordering::Relaxed)
            {
                break crate::tools::process::terminate_child_tree_and_wait(&mut child)?;
            }
            if start.elapsed() >= timeout {
                timed_out = true;
                break crate::tools::process::terminate_child_tree_and_wait(&mut child)?;
            }
            thread::sleep(Duration::from_millis(20));
        };
        if timed_out
            || stdout_truncated.load(Ordering::Relaxed)
            || stderr_truncated.load(Ordering::Relaxed)
        {
            let _ = crate::tools::process::terminate_child_tree_and_wait(&mut child);
        }
        let stdin_join_timed_out = if !stdin_done && stdin_error.is_none() {
            match recv_thread_completion_with_timeout(&stdin_rx, PIPE_READER_JOIN_TIMEOUT) {
                Some(Ok(())) => {
                    stdin_done = true;
                    false
                }
                Some(Err(error)) => {
                    stdin_error = Some(error);
                    false
                }
                None => true,
            }
        } else {
            false
        };
        if stdin_join_timed_out && stdin_error.is_none() {
            stdin_error = Some("hook stdin writer still blocked after cleanup".to_string());
        }
        if !stdin_done && stdin_error.is_none() {
            match stdin_rx.try_recv() {
                Ok(Ok(())) | Err(mpsc::TryRecvError::Empty | mpsc::TryRecvError::Disconnected) => {}
                Ok(Err(error)) => stdin_error = Some(error),
            }
        }
        let (_stdout, stdout_reader_timed_out) = recv_pipe_reader_with_timeout(&stdout_receiver);
        let (_stderr, stderr_reader_timed_out) = recv_pipe_reader_with_timeout(&stderr_receiver);
        let mut reader_warnings = Vec::new();
        if stdout_reader_timed_out {
            reader_warnings.push("stdout reader still blocked after cleanup");
        }
        if stderr_reader_timed_out {
            reader_warnings.push("stderr reader still blocked after cleanup");
        }
        let cleanup_warning =
            combine_cleanup_warning(cleanup.cleanup_warning.as_deref(), &reader_warnings);
        Ok(HookRun {
            exit_code: if timed_out {
                None
            } else {
                cleanup.status.as_ref().and_then(|status| status.code())
            },
            exited_successfully: cleanup
                .status
                .as_ref()
                .is_some_and(|status| status.success())
                && !timed_out,
            timed_out,
            stdout_truncated: stdout_truncated.load(Ordering::Relaxed),
            stderr_truncated: stderr_truncated.load(Ordering::Relaxed),
            cleanup_warning,
            stdin_error,
        })
    }
}

#[derive(Debug, Clone)]
struct HookRun {
    exit_code: Option<i32>,
    exited_successfully: bool,
    timed_out: bool,
    stdout_truncated: bool,
    stderr_truncated: bool,
    cleanup_warning: Option<String>,
    stdin_error: Option<String>,
}

impl HookRun {
    fn stdin_error(error: io::Error) -> Self {
        Self {
            exit_code: None,
            exited_successfully: false,
            timed_out: false,
            stdout_truncated: false,
            stderr_truncated: false,
            cleanup_warning: None,
            stdin_error: Some(error.to_string()),
        }
    }

    fn success(&self) -> bool {
        self.exited_successfully
            && !self.timed_out
            && !self.stdout_truncated
            && !self.stderr_truncated
            && self.cleanup_warning.is_none()
            && self.stdin_error.is_none()
    }

    fn category(&self) -> HookFailureCategory {
        if self.stdin_error.is_some() {
            HookFailureCategory::Stdin
        } else if self.cleanup_warning.is_some() {
            HookFailureCategory::Runner
        } else if self.timed_out {
            HookFailureCategory::Timeout
        } else if self.stdout_truncated || self.stderr_truncated {
            HookFailureCategory::OutputLimit
        } else {
            HookFailureCategory::Exit
        }
    }

    fn sanitized_summary(&self) -> String {
        if let Some(error) = &self.stdin_error {
            return format!("stdin write failed: {}", redact_sensitive_text(error));
        }
        if let Some(warning) = &self.cleanup_warning {
            return format!(
                "hook cleanup incomplete: {}",
                redact_sensitive_text(warning)
            );
        }
        if self.timed_out {
            return "hook timed out".to_string();
        }
        if self.stdout_truncated || self.stderr_truncated {
            return "hook output exceeded configured capture limit; stdout/stderr suppressed"
                .to_string();
        }
        format!(
            "hook exited with status {:?}; stdout/stderr suppressed",
            self.exit_code
        )
    }
}

fn build_payload(
    cwd: &Path,
    phase: HookPhase,
    hook: &HookDefinition,
    call: &ToolCall,
    result: Option<&ToolResult>,
    settings: &HookSettings,
) -> Value {
    let payload_mode = hook.payload.unwrap_or(settings.payload);
    let request = match payload_mode {
        HookPayloadMode::Full => call.arguments.clone(),
        HookPayloadMode::Redacted => redact_json(&call.arguments, true),
    };
    let mut payload = json!({
        "phase": phase.as_str(),
        "hook": {"label": hook.effective_label()},
        "tool": {"name": call.name, "call_id": call.id},
        "cwd": cwd.display().to_string(),
        "payload_mode": payload_mode.as_str(),
        "request": request,
    });
    if let Some(result) = result {
        payload["result"] = match payload_mode {
            HookPayloadMode::Full => serde_json::to_value(result)
                .unwrap_or_else(|_| json!({"error":"serialization failed"})),
            HookPayloadMode::Redacted => json!({
                "tool_name": result.tool_name,
                "success": result.success,
                "content": "<redacted:tool-output>",
                "metadata": redact_json(&result.metadata, true),
            }),
        };
    }
    payload
}

fn redact_json(value: &Value, redact_large_or_sensitive_content: bool) -> Value {
    match value {
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(key, value)| {
                    let redacted = if is_credential_like_key(key) {
                        json!("<redacted>")
                    } else if redact_large_or_sensitive_content && is_sensitive_payload_key(key) {
                        summarize_value(key, value)
                    } else {
                        redact_json(value, redact_large_or_sensitive_content)
                    };
                    (key.clone(), redacted)
                })
                .collect(),
        ),
        Value::Array(values) => Value::Array(
            values
                .iter()
                .map(|value| redact_json(value, redact_large_or_sensitive_content))
                .collect(),
        ),
        Value::String(text) => Value::String(redact_sensitive_text(text)),
        other => other.clone(),
    }
}

fn is_sensitive_payload_key(key: &str) -> bool {
    let key = key.to_ascii_lowercase();
    matches!(
        key.as_str(),
        "command"
            | "cmd"
            | "content"
            | "oldtext"
            | "old_text"
            | "newtext"
            | "new_text"
            | "stdout"
            | "stderr"
            | "output"
    )
}

fn summarize_value(key: &str, value: &Value) -> Value {
    let kind = if matches!(
        key.to_ascii_lowercase().as_str(),
        "stdout" | "stderr" | "output"
    ) {
        "tool-output"
    } else if matches!(key.to_ascii_lowercase().as_str(), "command" | "cmd") {
        "command"
    } else {
        "content"
    };
    let bytes = match value {
        Value::String(text) => text.len(),
        other => other.to_string().len(),
    };
    json!({"redacted": true, "kind": kind, "bytes": bytes})
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{HookDefinition, HookFailurePolicy, HookPayloadMode, HookSettings};
    use std::fs;

    fn call(name: &str, arguments: Value) -> ToolCall {
        ToolCall {
            id: "call_1".to_string(),
            name: name.to_string(),
            arguments,
        }
    }

    #[test]
    fn redacted_payload_omits_sensitive_fields_and_command_bodies() {
        let settings = HookSettings::default();
        let hook = HookDefinition {
            label: Some("audit".into()),
            command: "true".into(),
            ..HookDefinition::default()
        };
        let call = call(
            "bash",
            json!({
                "command":"echo sk-secret Authorization: Bearer abcdefghijklmnop",
                "api_key":"sk-test-secret",
                "accountId":"acct-secret"
            }),
        );
        let payload = build_payload(
            Path::new("/tmp"),
            HookPhase::Before,
            &hook,
            &call,
            None,
            &settings,
        );
        let text = payload.to_string();
        assert!(text.contains("<redacted>"));
        assert!(text.contains("redacted"));
        assert!(!text.contains("sk-test-secret"));
        assert!(!text.contains("acct-secret"));
        assert!(!text.contains("Bearer abcdefghijklmnop"));
        assert!(!text.contains("echo sk-secret"));
    }

    #[test]
    fn full_payload_opt_in_includes_original_arguments() {
        let settings = HookSettings {
            payload: HookPayloadMode::Redacted,
            ..HookSettings::default()
        };
        let hook = HookDefinition {
            label: Some("trusted".into()),
            command: "true".into(),
            payload: Some(HookPayloadMode::Full),
            ..HookDefinition::default()
        };
        let call = call(
            "write",
            json!({"path":"a.txt","content":"secret file content"}),
        );
        let payload = build_payload(
            Path::new("/tmp"),
            HookPhase::Before,
            &hook,
            &call,
            None,
            &settings,
        );
        assert_eq!(payload["request"]["content"], "secret file content");
    }

    #[cfg(unix)]
    #[test]
    fn hook_runtime_sends_json_on_stdin_and_respects_cwd() {
        let temp = tempfile::TempDir::new().unwrap();
        let settings = HookSettings {
            enabled: true,
            before_tool: vec![HookDefinition {
                label: Some("capture".into()),
                command: "cat > hook.json".into(),
                ..HookDefinition::default()
            }],
            ..HookSettings::default()
        };
        let runtime = HookRuntime::new(temp.path(), settings, true).unwrap();
        let outcome = runtime.run_before(&call("read", json!({"path":"file.txt"})));
        assert!(matches!(outcome.action, HookAction::Continue));
        let written = fs::read_to_string(temp.path().join("hook.json")).unwrap();
        assert!(written.contains("before_tool"));
        assert!(written.contains("read"));
    }

    #[cfg(unix)]
    #[test]
    fn hook_runtime_rejects_cwd_escape_before_spawn() {
        let temp = tempfile::TempDir::new().unwrap();
        let marker_name = format!(
            "{}-hook-escape-marker",
            temp.path().file_name().unwrap().to_string_lossy()
        );
        let marker = temp.path().parent().unwrap().join(&marker_name);
        let _ = fs::remove_file(&marker);
        let settings = HookSettings {
            enabled: true,
            before_tool: vec![HookDefinition {
                label: Some("escape".into()),
                command: format!("printf spawned > ../{marker_name}"),
                failure_policy: Some(HookFailurePolicy::Warn),
                ..HookDefinition::default()
            }],
            ..HookSettings::default()
        };
        let runtime = HookRuntime::new(temp.path(), settings, true).unwrap();
        let outcome = runtime.run_before(&call("read", json!({"path":"file.txt"})));

        assert!(matches!(outcome.action, HookAction::Continue));
        assert_eq!(outcome.diagnostics[0].category, HookFailureCategory::Runner);
        assert!(
            outcome.diagnostics[0]
                .message
                .contains("cwd-scope preflight"),
            "{}",
            outcome.diagnostics[0].message
        );
        assert!(!marker.exists());
    }

    #[cfg(unix)]
    #[test]
    fn hook_output_truncation_is_classified_as_failure() {
        let temp = tempfile::TempDir::new().unwrap();
        let settings = HookSettings {
            enabled: true,
            stdout_max_bytes: 4,
            before_tool: vec![HookDefinition {
                label: Some("loud".into()),
                command: "printf 123456789".into(),
                failure_policy: Some(HookFailurePolicy::Warn),
                ..HookDefinition::default()
            }],
            ..HookSettings::default()
        };
        let runtime = HookRuntime::new(temp.path(), settings, true).unwrap();
        let outcome = runtime.run_before(&call("read", json!({"path":"file.txt"})));
        assert!(matches!(outcome.action, HookAction::Continue));
        assert_eq!(
            outcome.diagnostics[0].category,
            HookFailureCategory::OutputLimit
        );
        assert!(!outcome.diagnostics[0].message.contains("123456789"));
    }

    #[cfg(unix)]
    #[test]
    fn hook_timeout_uses_failure_policy() {
        let temp = tempfile::TempDir::new().unwrap();
        let settings = HookSettings {
            enabled: true,
            timeout_seconds: 1,
            before_tool: vec![HookDefinition {
                label: Some("slow".into()),
                command: "sleep 5".into(),
                failure_policy: Some(HookFailurePolicy::Block),
                ..HookDefinition::default()
            }],
            ..HookSettings::default()
        };
        let runtime = HookRuntime::new(temp.path(), settings, true).unwrap();
        let outcome = runtime.run_before(&call("read", json!({"path":"file.txt"})));
        assert!(matches!(outcome.action, HookAction::Block(_)));
    }

    #[cfg(unix)]
    #[test]
    fn large_full_payload_to_non_reading_hook_times_out_instead_of_blocking_stdin() {
        let temp = tempfile::TempDir::new().unwrap();
        let script = temp.path().join("hold.sh");
        fs::write(&script, "#!/bin/sh\nsleep 5\n").unwrap();
        let mut permissions = fs::metadata(&script).unwrap().permissions();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            permissions.set_mode(0o755);
        }
        fs::set_permissions(&script, permissions).unwrap();
        let settings = HookSettings {
            enabled: true,
            payload: HookPayloadMode::Full,
            timeout_seconds: 1,
            before_tool: vec![HookDefinition {
                label: Some("non-reader".into()),
                command: "./hold.sh".into(),
                failure_policy: Some(HookFailurePolicy::Block),
                ..HookDefinition::default()
            }],
            ..HookSettings::default()
        };
        let runtime = HookRuntime::new(temp.path(), settings, true).unwrap();
        let start = Instant::now();
        let outcome = runtime.run_before(&call(
            "write",
            json!({"path":"file.txt","content":"x".repeat(256 * 1024)}),
        ));
        assert!(start.elapsed() < Duration::from_secs(3));
        match outcome.action {
            HookAction::Block(diagnostic) => {
                assert!(
                    matches!(
                        diagnostic.category,
                        HookFailureCategory::Timeout | HookFailureCategory::Stdin
                    ),
                    "unexpected category: {:?}",
                    diagnostic.category
                );
                assert!(!diagnostic.message.contains(&"x".repeat(128)));
            }
            other => panic!("expected blocking timeout, got {other:?}"),
        }
    }

    #[cfg(unix)]
    #[test]
    fn oversized_hook_stdin_payload_fails_before_spawn() {
        let temp = tempfile::TempDir::new().unwrap();
        let marker = temp.path().join("should-not-exist");
        let settings = HookSettings {
            enabled: true,
            payload: HookPayloadMode::Full,
            before_tool: vec![HookDefinition {
                label: Some("too-large".into()),
                command: "printf spawned > should-not-exist".into(),
                failure_policy: Some(HookFailurePolicy::Warn),
                ..HookDefinition::default()
            }],
            ..HookSettings::default()
        };
        let runtime = HookRuntime::new(temp.path(), settings, true).unwrap();
        let outcome = runtime.run_before(&call(
            "write",
            json!({"path":"file.txt","content":"x".repeat(HOOK_MAX_STDIN_BYTES + 1)}),
        ));
        assert!(matches!(outcome.action, HookAction::Continue));
        assert_eq!(outcome.diagnostics[0].category, HookFailureCategory::Stdin);
        assert!(!marker.exists());
    }
}
