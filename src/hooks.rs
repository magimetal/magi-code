use crate::{
    config::{HookDefinition, HookFailurePolicy, HookPayloadMode, HookSettings},
    output::{
        ActivityEvent, ActivityId, ActivityKind, ActivityMetadata, ActivitySender, ActivityStatus,
        ToolDispatchContext, is_credential_like_key, redact_sensitive_text,
    },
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
    error::Error,
    fmt,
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
const HOOK_LIFECYCLE_MESSAGE_MAX_CHARS: usize = 1024;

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum HookLifecycleStatus {
    Started,
    Success,
    Failed,
}

impl HookLifecycleStatus {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Started => "started",
            Self::Success => "success",
            Self::Failed => "failed",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct HookLifecycleRecord {
    pub(crate) phase: HookPhase,
    pub(crate) target_tool: String,
    pub(crate) status: HookLifecycleStatus,
    pub(crate) policy: HookFailurePolicy,
    pub(crate) label: String,
    pub(crate) category: Option<HookFailureCategory>,
    pub(crate) target_ran: bool,
    pub(crate) tool_call_id: Option<String>,
    pub(crate) activity_id: Option<String>,
    pub(crate) hook_index: usize,
    pub(crate) elapsed_ms: Option<u128>,
    pub(crate) message: Option<String>,
}

impl HookLifecycleRecord {
    fn started(
        phase: HookPhase,
        call: &ToolCall,
        hook: &HookDefinition,
        hook_index: usize,
        context: Option<&ToolDispatchContext>,
        target_ran: bool,
        default_policy: HookFailurePolicy,
    ) -> Self {
        let activity_id = Some(hook_activity_id(
            context.and_then(|context| context.parent_activity_id.as_ref()),
            phase,
            call,
            hook_index,
        ))
        .map(|id| id.as_str().to_string());
        let tool_call_id = (!call.id.trim().is_empty()).then(|| redact_sensitive_text(&call.id));
        Self {
            phase,
            target_tool: redact_sensitive_text(&call.name),
            status: HookLifecycleStatus::Started,
            policy: hook.failure_policy.unwrap_or(default_policy),
            label: redact_sensitive_text(&hook.effective_label()),
            category: None,
            target_ran,
            tool_call_id,
            activity_id,
            hook_index,
            elapsed_ms: None,
            message: None,
        }
    }

    fn success(mut self, elapsed_ms: Option<u128>) -> Self {
        self.status = HookLifecycleStatus::Success;
        self.elapsed_ms = elapsed_ms;
        self
    }

    fn failed(mut self, diagnostic: &HookDiagnostic, elapsed_ms: Option<u128>) -> Self {
        self.status = HookLifecycleStatus::Failed;
        self.category = Some(diagnostic.category.clone());
        self.policy = diagnostic.policy;
        self.elapsed_ms = elapsed_ms;
        self.message = Some(bounded_lifecycle_message(&diagnostic.sanitized_message()));
        self
    }

    pub(crate) fn to_session_payload(&self) -> Value {
        json!({
            "phase": self.phase.as_str(),
            "label": self.label,
            "target_tool": self.target_tool,
            "status": self.status.as_str(),
            "policy": self.policy.as_str(),
            "category": self.category.as_ref().map(HookFailureCategory::as_str),
            "target_ran": self.target_ran,
            "tool_call_id": self.tool_call_id,
            "activity_id": self.activity_id,
            "hook_index": self.hook_index,
            "elapsed_ms": self.elapsed_ms,
            "message": self.message,
        })
    }
}

fn bounded_lifecycle_message(message: &str) -> String {
    let redacted = redact_sensitive_text(message);
    let mut chars = redacted.chars();
    let truncated: String = chars
        .by_ref()
        .take(HOOK_LIFECYCLE_MESSAGE_MAX_CHARS)
        .collect();
    if chars.next().is_some() {
        format!("{truncated}…")
    } else {
        truncated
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

#[derive(Debug, Clone)]
pub(crate) struct HookPolicyError {
    diagnostic: HookDiagnostic,
}

impl HookPolicyError {
    pub(crate) fn new(diagnostic: HookDiagnostic) -> Self {
        Self { diagnostic }
    }

    pub(crate) fn parent_safe_summary(&self) -> &'static str {
        "child subagent stopped by local hook policy; inspect child session JSONL for local hook details"
    }
}

impl fmt::Display for HookPolicyError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.diagnostic.sanitized_message())
    }
}

impl Error for HookPolicyError {}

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
    pub(crate) lifecycle_records: Vec<HookLifecycleRecord>,
}

impl HookOutcome {
    fn continue_with(
        diagnostics: Vec<HookDiagnostic>,
        lifecycle_records: Vec<HookLifecycleRecord>,
    ) -> Self {
        Self {
            action: HookAction::Continue,
            diagnostics,
            lifecycle_records,
        }
    }
}

#[derive(Clone)]
struct HookActivityTarget {
    id: ActivityId,
    parent_id: Option<ActivityId>,
    sender: ActivitySender,
    policy: HookFailurePolicy,
    label: String,
}

fn hook_activity_id(
    parent_id: Option<&ActivityId>,
    phase: HookPhase,
    call: &ToolCall,
    index: usize,
) -> ActivityId {
    let phase = phase.as_str();
    if let Some(parent_id) = parent_id {
        return ActivityId::new(format!("{}/{phase}-hook-{index}", parent_id.as_str()));
    }
    let call_key = if call.id.trim().is_empty() {
        call.name.as_str()
    } else {
        call.id.as_str()
    };
    ActivityId::new(format!("hook/{call_key}/{phase}/{index}"))
}

fn emit_hook_activity_started(
    activity: &Option<HookActivityTarget>,
    phase: HookPhase,
    call: &ToolCall,
) {
    if let Some(activity) = activity {
        (activity.sender)(ActivityEvent::Started {
            id: activity.id.clone(),
            parent_id: activity.parent_id.clone(),
            kind: ActivityKind::Hook,
            status: ActivityStatus::Running,
            metadata: hook_activity_metadata(
                phase,
                call,
                &activity.label,
                ActivityStatus::Running,
                None,
                activity.policy,
            ),
        });
    }
}

fn emit_hook_activity_success(
    activity: &Option<HookActivityTarget>,
    phase: HookPhase,
    call: &ToolCall,
) {
    if let Some(activity) = activity {
        (activity.sender)(ActivityEvent::Finished {
            id: activity.id.clone(),
            status: ActivityStatus::Success,
            metadata: Some(hook_activity_metadata(
                phase,
                call,
                &activity.label,
                ActivityStatus::Success,
                None,
                activity.policy,
            )),
        });
    }
}

fn emit_hook_activity_failed(
    activity: &Option<HookActivityTarget>,
    phase: HookPhase,
    call: &ToolCall,
    diagnostic: &HookDiagnostic,
) {
    if let Some(activity) = activity {
        (activity.sender)(ActivityEvent::Finished {
            id: activity.id.clone(),
            status: ActivityStatus::Failed,
            metadata: Some(hook_activity_metadata(
                phase,
                call,
                &activity.label,
                ActivityStatus::Failed,
                Some(diagnostic.category.as_str()),
                diagnostic.policy,
            )),
        });
    }
}

fn hook_activity_metadata(
    phase: HookPhase,
    call: &ToolCall,
    label: &str,
    status: ActivityStatus,
    category: Option<&str>,
    policy: HookFailurePolicy,
) -> ActivityMetadata {
    let label = redact_sensitive_text(label);
    let tool_name = redact_sensitive_text(&call.name);
    let status_text = match status {
        ActivityStatus::Queued => "queued",
        ActivityStatus::Running => "running",
        ActivityStatus::Writing => "writing",
        ActivityStatus::Success => "success",
        ActivityStatus::Failed => "failed",
        ActivityStatus::Canceled => "canceled",
    };
    let mut fields = vec![
        ("phase".to_string(), phase.as_str().to_string()),
        ("hook_label".to_string(), label.clone()),
        ("target_tool".to_string(), tool_name.clone()),
        ("status".to_string(), status_text.to_string()),
        ("policy".to_string(), policy.as_str().to_string()),
    ];
    if let Some(category) = category {
        fields.push(("category".to_string(), category.to_string()));
    }
    let mut detail = format!(
        "{} hook '{}' for tool '{}' {}",
        phase.as_str(),
        label,
        tool_name,
        status_text
    );
    if let Some(category) = category {
        detail.push_str(&format!(" category={category} policy={}", policy.as_str()));
    }
    ActivityMetadata {
        label: format!("{} hook {label} on {tool_name}", phase.as_str()),
        detail: Some(redact_sensitive_text(&detail)),
        fields,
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

    pub(crate) fn clone_for_cwd(&self, cwd: impl Into<PathBuf>) -> anyhow::Result<Self> {
        Self::new(cwd, self.settings.clone(), self.bash_absolute_paths)
    }

    pub(crate) fn is_inert(&self) -> bool {
        !self.settings.enabled
            || (self.settings.before_tool.is_empty() && self.settings.after_tool.is_empty())
    }

    #[cfg(test)]
    pub(crate) fn run_before(&self, call: &ToolCall) -> HookOutcome {
        self.run_phase(HookPhase::Before, call, None, None)
    }

    pub(crate) fn run_before_with_activity(
        &self,
        call: &ToolCall,
        context: &ToolDispatchContext,
    ) -> HookOutcome {
        self.run_phase(HookPhase::Before, call, None, Some(context))
    }

    pub(crate) fn run_after_with_activity(
        &self,
        call: &ToolCall,
        result: &ToolResult,
        context: &ToolDispatchContext,
    ) -> HookOutcome {
        self.run_phase(HookPhase::After, call, Some(result), Some(context))
    }

    fn run_phase(
        &self,
        phase: HookPhase,
        call: &ToolCall,
        result: Option<&ToolResult>,
        context: Option<&ToolDispatchContext>,
    ) -> HookOutcome {
        if self.is_inert() {
            return HookOutcome::continue_with(Vec::new(), Vec::new());
        }
        let hooks = match phase {
            HookPhase::Before => &self.settings.before_tool,
            HookPhase::After => &self.settings.after_tool,
        };
        let mut diagnostics = Vec::new();
        let mut lifecycle_records = Vec::new();
        for (index, hook) in hooks
            .iter()
            .enumerate()
            .filter(|(_, hook)| hook.matches_tool(&call.name))
        {
            let activity = self.hook_activity(context, phase, call, hook, index);
            let started_record = HookLifecycleRecord::started(
                phase,
                call,
                hook,
                index,
                context,
                result.is_some(),
                self.settings.failure_policy,
            );
            lifecycle_records.push(started_record.clone());
            emit_hook_activity_started(&activity, phase, call);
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
                    lifecycle_records.push(started_record.failed(&diagnostic, None));
                    emit_hook_activity_failed(&activity, phase, call, &diagnostic);
                    return self.apply_policy(diagnostic, diagnostics, lifecycle_records);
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
                lifecycle_records.push(started_record.failed(&diagnostic, None));
                emit_hook_activity_failed(&activity, phase, call, &diagnostic);
                let policy = hook.failure_policy.unwrap_or(self.settings.failure_policy);
                match policy {
                    HookFailurePolicy::Ignore => {}
                    HookFailurePolicy::Warn => diagnostics.push(diagnostic),
                    HookFailurePolicy::Block | HookFailurePolicy::Fail => {
                        return self.apply_policy(diagnostic, diagnostics, lifecycle_records);
                    }
                }
                continue;
            }
            let run_started = Instant::now();
            match self.run_command(&hook.command, &payload_text, hook) {
                Ok(run) if run.success() => {
                    lifecycle_records
                        .push(started_record.success(Some(run_started.elapsed().as_millis())));
                    emit_hook_activity_success(&activity, phase, call);
                }
                Ok(run) => {
                    let diagnostic = self.diagnostic(
                        phase,
                        call,
                        hook,
                        run.category(),
                        result.is_some(),
                        run.sanitized_summary(),
                    );
                    lifecycle_records.push(
                        started_record.failed(&diagnostic, Some(run_started.elapsed().as_millis())),
                    );
                    emit_hook_activity_failed(&activity, phase, call, &diagnostic);
                    let policy = hook.failure_policy.unwrap_or(self.settings.failure_policy);
                    match policy {
                        HookFailurePolicy::Ignore => {}
                        HookFailurePolicy::Warn => diagnostics.push(diagnostic),
                        HookFailurePolicy::Block | HookFailurePolicy::Fail => {
                            return self.apply_policy(diagnostic, diagnostics, lifecycle_records);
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
                    lifecycle_records.push(
                        started_record.failed(&diagnostic, Some(run_started.elapsed().as_millis())),
                    );
                    emit_hook_activity_failed(&activity, phase, call, &diagnostic);
                    let policy = hook.failure_policy.unwrap_or(self.settings.failure_policy);
                    match policy {
                        HookFailurePolicy::Ignore => {}
                        HookFailurePolicy::Warn => diagnostics.push(diagnostic),
                        HookFailurePolicy::Block | HookFailurePolicy::Fail => {
                            return self.apply_policy(diagnostic, diagnostics, lifecycle_records);
                        }
                    }
                }
            }
        }
        HookOutcome::continue_with(diagnostics, lifecycle_records)
    }

    fn hook_activity(
        &self,
        context: Option<&ToolDispatchContext>,
        phase: HookPhase,
        call: &ToolCall,
        hook: &HookDefinition,
        index: usize,
    ) -> Option<HookActivityTarget> {
        if !self.settings.show_in_tui {
            return None;
        }
        let context = context?;
        let sender = context.activity_sender.as_ref()?.clone();
        let id = hook_activity_id(context.parent_activity_id.as_ref(), phase, call, index);
        Some(HookActivityTarget {
            id,
            parent_id: context.parent_activity_id.clone(),
            sender,
            policy: hook.failure_policy.unwrap_or(self.settings.failure_policy),
            label: hook.effective_label(),
        })
    }

    fn apply_policy(
        &self,
        diagnostic: HookDiagnostic,
        mut diagnostics: Vec<HookDiagnostic>,
        lifecycle_records: Vec<HookLifecycleRecord>,
    ) -> HookOutcome {
        match diagnostic.policy {
            HookFailurePolicy::Ignore => HookOutcome::continue_with(diagnostics, lifecycle_records),
            HookFailurePolicy::Warn => {
                diagnostics.push(diagnostic);
                HookOutcome::continue_with(diagnostics, lifecycle_records)
            }
            HookFailurePolicy::Block => HookOutcome {
                action: HookAction::Block(diagnostic),
                diagnostics,
                lifecycle_records,
            },
            HookFailurePolicy::Fail => HookOutcome {
                action: HookAction::Fail(diagnostic),
                diagnostics,
                lifecycle_records,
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

    fn collect_activity_context() -> (
        ToolDispatchContext,
        Arc<std::sync::Mutex<Vec<ActivityEvent>>>,
    ) {
        let events = Arc::new(std::sync::Mutex::new(Vec::new()));
        let captured = Arc::clone(&events);
        let sender: ActivitySender = Arc::new(move |event| {
            captured.lock().unwrap().push(event);
        });
        (
            ToolDispatchContext::new(Some(ActivityId::new("tool-parent")), Some(sender)),
            events,
        )
    }

    fn hook_event_count(events: &Arc<std::sync::Mutex<Vec<ActivityEvent>>>) -> usize {
        events.lock().unwrap().len()
    }

    #[test]
    fn hook_activity_metadata_is_typed_sanitized_and_excludes_payloads() {
        let secret = "sk-hookSecret123456";
        let call = call(
            "bash",
            json!({
                "command": format!("echo {secret}"),
                "stdout": "hidden stdout",
                "stderr": "hidden stderr",
                "api_key": secret
            }),
        );

        let metadata = hook_activity_metadata(
            HookPhase::Before,
            &call,
            &format!("audit {secret}"),
            ActivityStatus::Failed,
            Some("exit"),
            HookFailurePolicy::Warn,
        );
        let debug = format!("{metadata:?}");

        assert!(metadata.label.contains("before_tool hook"));
        assert!(
            metadata
                .fields
                .iter()
                .any(|(key, value)| key == "phase" && value == "before_tool")
        );
        assert!(
            metadata
                .fields
                .iter()
                .any(|(key, value)| key == "target_tool" && value == "bash")
        );
        assert!(
            metadata
                .fields
                .iter()
                .any(|(key, value)| key == "category" && value == "exit")
        );
        assert!(debug.contains("<redacted>"));
        assert!(!debug.contains(secret));
        assert!(!debug.contains("hidden stdout"));
        assert!(!debug.contains("hidden stderr"));
        assert!(!debug.contains("echo"));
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
    fn cloned_hook_runtime_uses_child_cwd_not_parent_cwd() {
        let parent = tempfile::TempDir::new().unwrap();
        let child = tempfile::TempDir::new().unwrap();
        let settings = HookSettings {
            enabled: true,
            before_tool: vec![HookDefinition {
                label: Some("capture".into()),
                command: "cat > hook.json".into(),
                ..HookDefinition::default()
            }],
            ..HookSettings::default()
        };
        let parent_runtime = HookRuntime::new(parent.path(), settings, true).unwrap();
        let child_runtime = parent_runtime.clone_for_cwd(child.path()).unwrap();

        let outcome = child_runtime.run_before(&call("read", json!({"path":"file.txt"})));

        assert!(matches!(outcome.action, HookAction::Continue));
        assert!(!parent.path().join("hook.json").exists());
        let written = fs::read_to_string(child.path().join("hook.json")).unwrap();
        assert!(written.contains(&child.path().canonicalize().unwrap().display().to_string()));
        assert!(!written.contains(&parent.path().canonicalize().unwrap().display().to_string()));
    }

    #[cfg(unix)]
    #[test]
    fn cloned_hook_runtime_preserves_bash_absolute_path_policy() {
        let parent = tempfile::TempDir::new().unwrap();
        let child = tempfile::TempDir::new().unwrap();
        let settings = HookSettings {
            enabled: true,
            before_tool: vec![HookDefinition {
                label: Some("absolute".into()),
                command: "printf nope > /tmp/magi-code-hook-absolute-policy-marker".into(),
                failure_policy: Some(HookFailurePolicy::Warn),
                ..HookDefinition::default()
            }],
            ..HookSettings::default()
        };
        let runtime = HookRuntime::new(parent.path(), settings, false)
            .unwrap()
            .clone_for_cwd(child.path())
            .unwrap();

        let outcome = runtime.run_before(&call("read", json!({"path":"file.txt"})));

        assert!(matches!(outcome.action, HookAction::Continue));
        assert_eq!(outcome.diagnostics.len(), 1);
        assert_eq!(outcome.diagnostics[0].category, HookFailureCategory::Runner);
        assert!(outcome.diagnostics[0].message.contains("absolute path"));
    }

    #[cfg(unix)]
    #[test]
    fn cloned_inert_hook_runtime_produces_no_records() {
        let parent = tempfile::TempDir::new().unwrap();
        let child = tempfile::TempDir::new().unwrap();
        let settings = HookSettings {
            enabled: false,
            before_tool: vec![HookDefinition {
                label: Some("disabled".into()),
                command: "cat > should-not-exist".into(),
                ..HookDefinition::default()
            }],
            ..HookSettings::default()
        };
        let runtime = HookRuntime::new(parent.path(), settings, true)
            .unwrap()
            .clone_for_cwd(child.path())
            .unwrap();

        let outcome = runtime.run_before(&call("read", json!({"path":"file.txt"})));

        assert!(matches!(outcome.action, HookAction::Continue));
        assert!(outcome.diagnostics.is_empty());
        assert!(outcome.lifecycle_records.is_empty());
        assert!(!child.path().join("should-not-exist").exists());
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

    #[cfg(unix)]
    #[test]
    fn hook_activity_is_quiet_when_disabled_or_hidden() {
        let temp = tempfile::TempDir::new().unwrap();
        let (context, events) = collect_activity_context();
        let call = call("read", json!({"path":"file.txt"}));
        let hook = HookDefinition {
            label: Some("quiet".into()),
            command: "true".into(),
            ..HookDefinition::default()
        };

        let hidden = HookRuntime::new(
            temp.path(),
            HookSettings {
                enabled: true,
                show_in_tui: false,
                before_tool: vec![hook.clone()],
                ..HookSettings::default()
            },
            true,
        )
        .unwrap();
        let outcome = hidden.run_before_with_activity(&call, &context);
        assert!(matches!(outcome.action, HookAction::Continue));
        assert_eq!(hook_event_count(&events), 0);

        let disabled = HookRuntime::new(
            temp.path(),
            HookSettings {
                enabled: false,
                show_in_tui: true,
                before_tool: vec![hook],
                ..HookSettings::default()
            },
            true,
        )
        .unwrap();
        let outcome = disabled.run_before_with_activity(&call, &context);
        assert!(matches!(outcome.action, HookAction::Continue));
        assert_eq!(hook_event_count(&events), 0);
    }

    #[cfg(unix)]
    #[test]
    fn visible_successful_hooks_emit_start_and_success_without_diagnostic() {
        let temp = tempfile::TempDir::new().unwrap();
        let (context, events) = collect_activity_context();
        let runtime = HookRuntime::new(
            temp.path(),
            HookSettings {
                enabled: true,
                show_in_tui: true,
                before_tool: vec![HookDefinition {
                    label: Some("audit-before".into()),
                    command: "true".into(),
                    ..HookDefinition::default()
                }],
                after_tool: vec![HookDefinition {
                    label: Some("audit-after".into()),
                    command: "true".into(),
                    ..HookDefinition::default()
                }],
                ..HookSettings::default()
            },
            true,
        )
        .unwrap();
        let call = call("read", json!({"path":"file.txt"}));
        let result = ToolResult {
            tool_name: "read".to_string(),
            success: true,
            content: "ok".to_string(),
            metadata: json!({}),
            display: crate::tools::ToolResultDisplay::default(),
        };

        let before = runtime.run_before_with_activity(&call, &context);
        let after = runtime.run_after_with_activity(&call, &result, &context);
        assert!(before.diagnostics.is_empty());
        assert!(after.diagnostics.is_empty());
        assert_eq!(before.lifecycle_records.len(), 2);
        assert_eq!(
            before.lifecycle_records[0].status,
            HookLifecycleStatus::Started
        );
        assert_eq!(
            before.lifecycle_records[1].status,
            HookLifecycleStatus::Success
        );
        assert_eq!(after.lifecycle_records.len(), 2);
        assert_eq!(
            after.lifecycle_records[0].status,
            HookLifecycleStatus::Started
        );
        assert_eq!(
            after.lifecycle_records[1].status,
            HookLifecycleStatus::Success
        );

        let events = events.lock().unwrap();
        assert_eq!(events.len(), 4);
        assert!(matches!(
            &events[0],
            ActivityEvent::Started {
                parent_id: Some(parent_id),
                kind: ActivityKind::Hook,
                status: ActivityStatus::Running,
                metadata,
                ..
            } if parent_id.as_str() == "tool-parent"
                && metadata.fields.iter().any(|(key, value)| key == "phase" && value == "before_tool")
        ));
        assert!(matches!(
            &events[1],
            ActivityEvent::Finished {
                status: ActivityStatus::Success,
                metadata: Some(metadata),
                ..
            } if metadata.fields.iter().any(|(key, value)| key == "status" && value == "success")
        ));
        assert!(matches!(
            &events[2],
            ActivityEvent::Started { metadata, .. }
                if metadata.fields.iter().any(|(key, value)| key == "phase" && value == "after_tool")
        ));
        assert!(matches!(
            &events[3],
            ActivityEvent::Finished {
                status: ActivityStatus::Success,
                ..
            }
        ));
    }

    #[cfg(unix)]
    #[test]
    fn hidden_successful_hooks_emit_lifecycle_without_activity_or_diagnostic() {
        let temp = tempfile::TempDir::new().unwrap();
        let (context, events) = collect_activity_context();
        let runtime = HookRuntime::new(
            temp.path(),
            HookSettings {
                enabled: true,
                show_in_tui: false,
                before_tool: vec![HookDefinition {
                    label: Some("audit-before".into()),
                    command: "true".into(),
                    ..HookDefinition::default()
                }],
                ..HookSettings::default()
            },
            true,
        )
        .unwrap();

        let outcome =
            runtime.run_before_with_activity(&call("read", json!({"path":"file.txt"})), &context);

        assert!(matches!(outcome.action, HookAction::Continue));
        assert!(outcome.diagnostics.is_empty());
        assert_eq!(hook_event_count(&events), 0);
        assert_eq!(outcome.lifecycle_records.len(), 2);
        assert_eq!(
            outcome.lifecycle_records[0].status,
            HookLifecycleStatus::Started
        );
        assert_eq!(
            outcome.lifecycle_records[1].status,
            HookLifecycleStatus::Success
        );
        assert_eq!(outcome.lifecycle_records[1].label, "audit-before");
        assert_eq!(outcome.lifecycle_records[1].target_tool, "read");
    }

    #[cfg(unix)]
    #[test]
    fn failed_hook_lifecycle_records_policy_and_sanitized_message() {
        let temp = tempfile::TempDir::new().unwrap();
        let secret = "sk-hookSecret123456";
        let runtime = HookRuntime::new(
            temp.path(),
            HookSettings {
                enabled: true,
                show_in_tui: false,
                before_tool: vec![HookDefinition {
                    label: Some(format!("audit {secret}")),
                    command: "exit 9".into(),
                    failure_policy: Some(HookFailurePolicy::Ignore),
                    ..HookDefinition::default()
                }],
                ..HookSettings::default()
            },
            true,
        )
        .unwrap();

        let outcome =
            runtime.run_before(&call("bash", json!({"command": format!("echo {secret}")})));

        assert!(matches!(outcome.action, HookAction::Continue));
        assert!(outcome.diagnostics.is_empty());
        assert_eq!(outcome.lifecycle_records.len(), 2);
        let failed = &outcome.lifecycle_records[1];
        assert_eq!(failed.status, HookLifecycleStatus::Failed);
        assert_eq!(failed.policy, HookFailurePolicy::Ignore);
        assert_eq!(failed.category, Some(HookFailureCategory::Exit));
        let payload = failed.to_session_payload();
        let payload_text = payload.to_string();
        assert!(payload_text.contains("<redacted>"));
        assert!(!payload_text.contains(secret));
        assert!(payload.get("command").is_none());
        assert!(payload.get("stdout").is_none());
        assert!(payload.get("stderr").is_none());
        assert!(payload.get("request").is_none());
        assert!(payload.get("result").is_none());
    }
    #[cfg(unix)]
    #[test]
    fn visible_failed_hook_emits_failed_activity_with_category_and_policy() {
        let temp = tempfile::TempDir::new().unwrap();
        let (context, events) = collect_activity_context();
        let runtime = HookRuntime::new(
            temp.path(),
            HookSettings {
                enabled: true,
                show_in_tui: true,
                before_tool: vec![HookDefinition {
                    label: Some("failer".into()),
                    command: "exit 7".into(),
                    failure_policy: Some(HookFailurePolicy::Warn),
                    ..HookDefinition::default()
                }],
                ..HookSettings::default()
            },
            true,
        )
        .unwrap();

        let outcome =
            runtime.run_before_with_activity(&call("read", json!({"path":"file.txt"})), &context);
        assert_eq!(outcome.diagnostics.len(), 1);
        assert!(matches!(outcome.action, HookAction::Continue));

        let events = events.lock().unwrap();
        assert_eq!(events.len(), 2);
        assert!(matches!(
            events[0],
            ActivityEvent::Started {
                kind: ActivityKind::Hook,
                ..
            }
        ));
        assert!(matches!(
            &events[1],
            ActivityEvent::Finished {
                status: ActivityStatus::Failed,
                metadata: Some(metadata),
                ..
            } if metadata.fields.iter().any(|(key, value)| key == "category" && value == "exit")
                && metadata.fields.iter().any(|(key, value)| key == "policy" && value == "warn")
        ));
    }
}
