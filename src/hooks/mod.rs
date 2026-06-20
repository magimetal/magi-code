use crate::{
    config::{
        HookDefinition, HookFailurePolicy, HookPayloadMode, HookSettings, InjectedContentSettings,
    },
    hex::lower_hex,
    output::{
        ActivityEvent, ActivityId, ActivityKind, ActivityMetadata, ActivitySender, ActivityStatus,
        ToolDispatchContext, is_credential_like_key, redact_sensitive_text,
    },
    providers::{ChatMessage, ProviderConversationItem, ToolCall},
    shell::runtime::{self, ShellStdin},
    tools::{
        ToolResult, ToolSettings,
        process::{
            PIPE_READER_JOIN_TIMEOUT, combine_cleanup_warning, recv_pipe_reader_with_timeout,
            recv_thread_completion_with_timeout, spawn_bounded_pipe_reader,
        },
    },
};
use serde::Serialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    error::Error,
    fmt, fs,
    io::{self, Write},
    path::{Component, Path, PathBuf},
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
const HOOK_SCHEMA: &str = "magi-code.tool_hook";
const HOOK_SCHEMA_VERSION: u8 = 1;
const HOOK_PAYLOAD_REF_HARD_MAX_BYTES: usize = 16 * 1024 * 1024;
const MAX_AFFECTED_PATHS: usize = 16;
const MAX_AFFECTED_PATH_CHARS: usize = 1024;
const HOOK_PROVIDER_CONTEXT_SCHEMA_VERSION: u8 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum HookPhase {
    Before,
    After,
    AfterAssistant,
    AfterReasoning,
}

impl HookPhase {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Before => "before_tool",
            Self::After => "after_tool",
            Self::AfterAssistant => "after_assistant",
            Self::AfterReasoning => "after_reasoning",
        }
    }

    /// Phases that can inject provider-visible context via `context_items`.
    pub(crate) fn supports_context_injection(self) -> bool {
        matches!(
            self,
            Self::After | Self::AfterAssistant | Self::AfterReasoning
        )
    }

    /// Whether the target event has already occurred when the hook fires.
    pub(crate) fn is_after_event(self) -> bool {
        matches!(
            self,
            Self::After | Self::AfterAssistant | Self::AfterReasoning
        )
    }

    /// Whether `include_tools`/`exclude_tools` filtering applies to this phase.
    pub(crate) fn uses_tool_filter(self) -> bool {
        matches!(self, Self::Before | Self::After)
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum HookContextInjectionStatus {
    Success,
    InvalidJson,
    InvalidShape,
    UnsupportedRole,
    EmptyContent,
    OverLimit,
    HookFailed,
}

impl HookContextInjectionStatus {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Success => "success",
            Self::InvalidJson => "invalid_json",
            Self::InvalidShape => "invalid_shape",
            Self::UnsupportedRole => "unsupported_role",
            Self::EmptyContent => "empty_content",
            Self::OverLimit => "over_limit",
            Self::HookFailed => "hook_failed",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct HookContextInjectionRecord {
    pub(crate) phase: HookPhase,
    pub(crate) label: String,
    pub(crate) target_tool: String,
    pub(crate) status: HookContextInjectionStatus,
    pub(crate) item_count: usize,
    pub(crate) byte_count: usize,
    pub(crate) max_bytes: usize,
    pub(crate) hook_index: usize,
    pub(crate) tool_call_id: Option<String>,
    pub(crate) injection_id: String,
}

struct HookContextInjectionRecordInput<'a> {
    phase: HookPhase,
    call: &'a ToolCall,
    hook: &'a HookDefinition,
    hook_index: usize,
    status: HookContextInjectionStatus,
    item_count: usize,
    byte_count: usize,
    max_bytes: usize,
}

impl HookContextInjectionRecord {
    fn new(input: HookContextInjectionRecordInput<'_>) -> Self {
        let target_tool = redact_sensitive_text(&input.call.name);
        let tool_call_id =
            (!input.call.id.trim().is_empty()).then(|| redact_sensitive_text(&input.call.id));
        let target_id = tool_call_id.as_deref().unwrap_or(&target_tool);
        let injection_id = redact_sensitive_text(&format!(
            "{}:{}:{}",
            input.phase.as_str(),
            target_id,
            input.hook_index
        ));
        Self {
            phase: input.phase,
            label: redact_sensitive_text(&input.hook.effective_label()),
            target_tool,
            status: input.status,
            item_count: input.item_count,
            byte_count: input.byte_count,
            max_bytes: input.max_bytes,
            hook_index: input.hook_index,
            tool_call_id,
            injection_id,
        }
    }

    pub(crate) fn to_session_payload(&self) -> Value {
        json!({
            "schema_version": HOOK_PROVIDER_CONTEXT_SCHEMA_VERSION,
            "phase": self.phase.as_str(),
            "label": self.label,
            "target_tool": self.target_tool,
            "status": self.status.as_str(),
            "item_count": self.item_count,
            "byte_count": self.byte_count,
            "max_bytes": self.max_bytes,
            "hook_index": self.hook_index,
            "tool_call_id": self.tool_call_id,
            "injection_id": self.injection_id,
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
    pub(crate) context_items: Vec<ProviderConversationItem>,
    pub(crate) context_injection_records: Vec<HookContextInjectionRecord>,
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
            context_items: Vec::new(),
            context_injection_records: Vec::new(),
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
    bash_shell_expansion: bool,
    path_policies: HookPathPolicies,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct HookPathPolicies {
    read_absolute_paths: bool,
    edit_absolute_paths: bool,
    write_absolute_paths: bool,
    ffgrep_absolute_paths: bool,
    fffind_absolute_paths: bool,
}

impl HookPathPolicies {
    fn from_tool_settings(settings: &ToolSettings) -> Self {
        Self {
            read_absolute_paths: settings.read.absolute_paths,
            edit_absolute_paths: settings.edit.absolute_paths,
            write_absolute_paths: settings.write.absolute_paths,
            ffgrep_absolute_paths: settings.ffgrep.absolute_paths,
            fffind_absolute_paths: settings.fffind.absolute_paths,
        }
    }
}

impl Default for HookPathPolicies {
    fn default() -> Self {
        Self {
            read_absolute_paths: true,
            edit_absolute_paths: true,
            write_absolute_paths: true,
            ffgrep_absolute_paths: true,
            fffind_absolute_paths: true,
        }
    }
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
            bash_shell_expansion: true,
            path_policies: HookPathPolicies::default(),
        })
    }

    pub(crate) fn new_with_tool_settings(
        cwd: impl Into<PathBuf>,
        settings: HookSettings,
        tool_settings: &ToolSettings,
    ) -> anyhow::Result<Self> {
        let cwd = cwd.into().canonicalize()?;
        Ok(Self {
            settings,
            cwd,
            bash_absolute_paths: tool_settings.bash.absolute_paths,
            bash_shell_expansion: tool_settings.bash.shell_expansion,
            path_policies: HookPathPolicies::from_tool_settings(tool_settings),
        })
    }

    pub(crate) fn clone_for_cwd(&self, cwd: impl Into<PathBuf>) -> anyhow::Result<Self> {
        Self::new(cwd, self.settings.clone(), self.bash_absolute_paths).map(|mut cloned| {
            cloned.bash_shell_expansion = self.bash_shell_expansion;
            cloned.path_policies = self.path_policies;
            cloned
        })
    }

    pub(crate) fn is_inert(&self) -> bool {
        !self.settings.enabled
            || (self.settings.before_tool.is_empty()
                && self.settings.after_tool.is_empty()
                && self.settings.after_assistant.is_empty()
                && self.settings.after_reasoning.is_empty())
    }

    pub(crate) fn injected_content_settings(&self) -> InjectedContentSettings {
        self.settings.injected_content.clone()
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

    pub(crate) fn run_after_assistant(
        &self,
        message_id: &str,
        text: &str,
        context: &ToolDispatchContext,
    ) -> HookOutcome {
        let call = synthetic_text_call("assistant", message_id, text);
        self.run_phase(HookPhase::AfterAssistant, &call, None, Some(context))
    }

    pub(crate) fn run_after_reasoning(
        &self,
        message_id: &str,
        text: &str,
        context: &ToolDispatchContext,
    ) -> HookOutcome {
        let call = synthetic_text_call("reasoning", message_id, text);
        self.run_phase(HookPhase::AfterReasoning, &call, None, Some(context))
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
            HookPhase::AfterAssistant => &self.settings.after_assistant,
            HookPhase::AfterReasoning => &self.settings.after_reasoning,
        };
        let mut diagnostics = Vec::new();
        let mut lifecycle_records = Vec::new();
        let mut context_items = Vec::new();
        let mut context_injection_records = Vec::new();
        for (index, hook) in hooks
            .iter()
            .enumerate()
            .filter(|(_, hook)| !phase.uses_tool_filter() || hook.matches_tool(&call.name))
        {
            if let Some(context) = context
                && context.cancellation.is_canceled()
            {
                let diagnostic = self.diagnostic(
                    phase,
                    call,
                    hook,
                    HookFailureCategory::Runner,
                    phase.is_after_event(),
                    "prompt canceled".to_string(),
                );
                if phase.supports_context_injection()
                    && hook.effective_provider_context_injection(&self.settings)
                {
                    context_injection_records.push(hook_failed_context_injection_record(
                        phase,
                        call,
                        hook,
                        index,
                        hook.effective_provider_context_max_bytes(&self.settings),
                    ));
                }
                return self.apply_policy(
                    diagnostic,
                    diagnostics,
                    lifecycle_records,
                    context_injection_records,
                );
            }
            let activity = self.hook_activity(context, phase, call, hook, index);
            let started_record = HookLifecycleRecord::started(
                phase,
                call,
                hook,
                index,
                context,
                phase.is_after_event(),
                self.settings.failure_policy,
            );
            lifecycle_records.push(started_record.clone());
            emit_hook_activity_started(&activity, phase, call);
            let payload_artifacts =
                match self.build_payload(phase, hook, index, call, result, context) {
                    Ok(artifacts) => artifacts,
                    Err(error) => {
                        let diagnostic = self.diagnostic(
                            phase,
                            call,
                            hook,
                            HookFailureCategory::Runner,
                            phase.is_after_event(),
                            format!("hook payload construction failed: {error}"),
                        );
                        lifecycle_records.push(started_record.failed(&diagnostic, None));
                        emit_hook_activity_failed(&activity, phase, call, &diagnostic);
                        if phase.supports_context_injection()
                            && hook.effective_provider_context_injection(&self.settings)
                        {
                            context_injection_records.push(hook_failed_context_injection_record(
                                phase,
                                call,
                                hook,
                                index,
                                hook.effective_provider_context_max_bytes(&self.settings),
                            ));
                        }
                        return self.apply_policy(
                            diagnostic,
                            diagnostics,
                            lifecycle_records,
                            context_injection_records,
                        );
                    }
                };
            let payload_text = payload_artifacts.stdin_json.clone();
            if let Err(error) = runtime::preflight_bash_cwd_scope(
                &hook.command,
                self.bash_absolute_paths,
                self.bash_shell_expansion,
            ) {
                let diagnostic = self.diagnostic(
                    phase,
                    call,
                    hook,
                    HookFailureCategory::Runner,
                    phase.is_after_event(),
                    format!("hook command rejected: {error}"),
                );
                lifecycle_records.push(started_record.failed(&diagnostic, None));
                emit_hook_activity_failed(&activity, phase, call, &diagnostic);
                if phase.supports_context_injection()
                    && hook.effective_provider_context_injection(&self.settings)
                {
                    context_injection_records.push(hook_failed_context_injection_record(
                        phase,
                        call,
                        hook,
                        index,
                        hook.effective_provider_context_max_bytes(&self.settings),
                    ));
                }
                let policy = hook.failure_policy.unwrap_or(self.settings.failure_policy);
                match policy {
                    HookFailurePolicy::Ignore => {}
                    HookFailurePolicy::Warn => diagnostics.push(diagnostic),
                    HookFailurePolicy::Block | HookFailurePolicy::Fail => {
                        return self.apply_policy(
                            diagnostic,
                            diagnostics,
                            lifecycle_records,
                            context_injection_records,
                        );
                    }
                }
                continue;
            }
            let run_started = Instant::now();
            match self.run_command(
                &hook.command,
                &payload_text,
                hook,
                context.map(|context| &context.cancellation),
            ) {
                Ok(run) if run.success() => {
                    if phase.supports_context_injection()
                        && hook.effective_provider_context_injection(&self.settings)
                    {
                        let max_bytes = hook.effective_provider_context_max_bytes(&self.settings);
                        let parsed = parse_provider_context_stdout(&run.stdout, max_bytes);
                        context_injection_records.push(HookContextInjectionRecord::new(
                            HookContextInjectionRecordInput {
                                phase,
                                call,
                                hook,
                                hook_index: index,
                                status: parsed.status,
                                item_count: parsed.items.len(),
                                byte_count: parsed.byte_count,
                                max_bytes,
                            },
                        ));
                        context_items.extend(parsed.items);
                    }
                    lifecycle_records
                        .push(started_record.success(Some(run_started.elapsed().as_millis())));
                    emit_hook_activity_success(&activity, phase, call);
                }
                Ok(run) => {
                    if phase.supports_context_injection()
                        && hook.effective_provider_context_injection(&self.settings)
                    {
                        let max_bytes = hook.effective_provider_context_max_bytes(&self.settings);
                        context_injection_records.push(HookContextInjectionRecord::new(
                            HookContextInjectionRecordInput {
                                phase,
                                call,
                                hook,
                                hook_index: index,
                                status: HookContextInjectionStatus::HookFailed,
                                item_count: 0,
                                byte_count: 0,
                                max_bytes,
                            },
                        ));
                    }
                    let diagnostic = self.diagnostic(
                        phase,
                        call,
                        hook,
                        run.category(),
                        phase.is_after_event(),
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
                            return self.apply_policy(
                                diagnostic,
                                diagnostics,
                                lifecycle_records,
                                context_injection_records,
                            );
                        }
                    }
                }
                Err(error) => {
                    if phase.supports_context_injection()
                        && hook.effective_provider_context_injection(&self.settings)
                    {
                        let max_bytes = hook.effective_provider_context_max_bytes(&self.settings);
                        context_injection_records.push(HookContextInjectionRecord::new(
                            HookContextInjectionRecordInput {
                                phase,
                                call,
                                hook,
                                hook_index: index,
                                status: HookContextInjectionStatus::HookFailed,
                                item_count: 0,
                                byte_count: 0,
                                max_bytes,
                            },
                        ));
                    }
                    let diagnostic = self.diagnostic(
                        phase,
                        call,
                        hook,
                        HookFailureCategory::Runner,
                        phase.is_after_event(),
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
                            return self.apply_policy(
                                diagnostic,
                                diagnostics,
                                lifecycle_records,
                                context_injection_records,
                            );
                        }
                    }
                }
            }
        }
        HookOutcome {
            action: HookAction::Continue,
            diagnostics,
            lifecycle_records,
            context_items,
            context_injection_records,
        }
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
        context_injection_records: Vec<HookContextInjectionRecord>,
    ) -> HookOutcome {
        match diagnostic.policy {
            HookFailurePolicy::Ignore => HookOutcome {
                action: HookAction::Continue,
                diagnostics,
                lifecycle_records,
                context_items: Vec::new(),
                context_injection_records,
            },
            HookFailurePolicy::Warn => {
                diagnostics.push(diagnostic);
                HookOutcome {
                    action: HookAction::Continue,
                    diagnostics,
                    lifecycle_records,
                    context_items: Vec::new(),
                    context_injection_records,
                }
            }
            HookFailurePolicy::Block => HookOutcome {
                action: HookAction::Block(diagnostic),
                diagnostics,
                lifecycle_records,
                context_items: Vec::new(),
                context_injection_records,
            },
            HookFailurePolicy::Fail => HookOutcome {
                action: HookAction::Fail(diagnostic),
                diagnostics,
                lifecycle_records,
                context_items: Vec::new(),
                context_injection_records,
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
        cancellation: Option<&crate::agent::cancellation::AgentCancellation>,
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
        let mut child = runtime::spawn_platform_shell(command, &self.cwd, ShellStdin::Piped)?;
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
            if let Some(cancellation) = cancellation
                && cancellation.is_canceled()
            {
                break crate::tools::process::terminate_child_tree_and_wait(&mut child)?;
            }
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
        if let Some(cancellation) = cancellation
            && cancellation.is_canceled()
        {
            let _ = crate::tools::process::terminate_child_tree_and_wait(&mut child);
            return Err(crate::agent::cancellation::AgentRunCanceled.into());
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
        let (stdout, stdout_reader_timed_out) = recv_pipe_reader_with_timeout(&stdout_receiver);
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
            stdout,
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
    stdout: String,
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
            stdout: String::new(),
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

/// Construct a synthetic `ToolCall` representing an assistant or reasoning message.
/// Used to reuse the entire existing hook payload pipeline for `after_assistant`
/// and `after_reasoning` phases without tool-call/result state.
pub(crate) fn synthetic_text_call(name: &str, message_id: &str, text: &str) -> ToolCall {
    ToolCall {
        id: message_id.to_string(),
        name: name.to_string(),
        arguments: json!({"text": text}),
    }
}

fn hook_failed_context_injection_record(
    phase: HookPhase,
    call: &ToolCall,
    hook: &HookDefinition,
    hook_index: usize,
    max_bytes: usize,
) -> HookContextInjectionRecord {
    HookContextInjectionRecord::new(HookContextInjectionRecordInput {
        phase,
        call,
        hook,
        hook_index,
        status: HookContextInjectionStatus::HookFailed,
        item_count: 0,
        byte_count: 0,
        max_bytes,
    })
}

struct ProviderContextParseResult {
    status: HookContextInjectionStatus,
    items: Vec<ProviderConversationItem>,
    byte_count: usize,
}

fn parse_provider_context_stdout(stdout: &str, max_bytes: usize) -> ProviderContextParseResult {
    let parsed = match serde_json::from_str::<Value>(stdout) {
        Ok(parsed) => parsed,
        Err(_) => {
            return ProviderContextParseResult {
                status: HookContextInjectionStatus::InvalidJson,
                items: Vec::new(),
                byte_count: 0,
            };
        }
    };
    let Some(context_items) = parsed.get("context_items").and_then(Value::as_array) else {
        return ProviderContextParseResult {
            status: HookContextInjectionStatus::InvalidShape,
            items: Vec::new(),
            byte_count: 0,
        };
    };
    if context_items.is_empty() {
        return ProviderContextParseResult {
            status: HookContextInjectionStatus::InvalidShape,
            items: Vec::new(),
            byte_count: 0,
        };
    }

    let mut byte_count = 0usize;
    let mut items = Vec::with_capacity(context_items.len());
    for item in context_items {
        let Some(object) = item.as_object() else {
            return ProviderContextParseResult {
                status: HookContextInjectionStatus::InvalidShape,
                items: Vec::new(),
                byte_count: 0,
            };
        };
        let Some(role) = object.get("role").and_then(Value::as_str) else {
            return ProviderContextParseResult {
                status: HookContextInjectionStatus::InvalidShape,
                items: Vec::new(),
                byte_count: 0,
            };
        };
        if role != "user" {
            return ProviderContextParseResult {
                status: HookContextInjectionStatus::UnsupportedRole,
                items: Vec::new(),
                byte_count: 0,
            };
        }
        let Some(content) = object.get("content").and_then(Value::as_str) else {
            return ProviderContextParseResult {
                status: HookContextInjectionStatus::InvalidShape,
                items: Vec::new(),
                byte_count: 0,
            };
        };
        if content.trim().is_empty() {
            return ProviderContextParseResult {
                status: HookContextInjectionStatus::EmptyContent,
                items: Vec::new(),
                byte_count: 0,
            };
        }
        byte_count = byte_count.saturating_add(content.len());
        if byte_count > max_bytes {
            return ProviderContextParseResult {
                status: HookContextInjectionStatus::OverLimit,
                items: Vec::new(),
                byte_count,
            };
        }
        items.push(ProviderConversationItem::Message(ChatMessage::user(
            content,
        )));
    }

    ProviderContextParseResult {
        status: HookContextInjectionStatus::Success,
        items,
        byte_count,
    }
}

struct HookPayloadArtifacts {
    stdin_json: String,
    cleanup_paths: Vec<PathBuf>,
}

impl Drop for HookPayloadArtifacts {
    fn drop(&mut self) {
        for path in &self.cleanup_paths {
            let _ = fs::remove_file(path);
            if let Some(parent) = path.parent() {
                let _ = fs::remove_dir(parent);
            }
        }
    }
}

#[derive(Serialize)]
struct HookContextEnvelope {
    cwd: String,
    session_id: Option<String>,
    session_path: Option<String>,
    provider_id: Option<String>,
    model_id: Option<String>,
    agent_id: Option<String>,
    invocation_mode: String,
    turn_id: Option<String>,
    message_id: Option<String>,
    subagent: bool,
    timestamp: String,
}

#[derive(Serialize)]
struct AffectedPath {
    path: String,
    kind: &'static str,
    source: &'static str,
}

#[derive(Serialize)]
struct PayloadRef {
    path: String,
    bytes: usize,
    payload_mode: &'static str,
    media_type: &'static str,
    digest_sha256: String,
}

impl HookRuntime {
    fn build_payload(
        &self,
        phase: HookPhase,
        hook: &HookDefinition,
        hook_index: usize,
        call: &ToolCall,
        result: Option<&ToolResult>,
        context: Option<&ToolDispatchContext>,
    ) -> anyhow::Result<HookPayloadArtifacts> {
        let payload_mode = hook.payload.unwrap_or(self.settings.payload);
        let request = request_payload(payload_mode, call);
        let result_payload = result.map(|result| result_payload(payload_mode, result));
        let affected_paths = affected_paths_for_call(&self.cwd, call, self.path_policies);
        let context_envelope = context_envelope(&self.cwd, context);
        let envelope = envelope_value(EnvelopeValueInput {
            phase,
            hook,
            hook_index,
            call,
            context: &context_envelope,
            affected_paths: &affected_paths,
            payload_mode,
            failure_policy: hook.failure_policy.unwrap_or(self.settings.failure_policy),
            payload: json!({"inline": true, "status": "inline", "data": payload_body(&request, result_payload.as_ref())}),
            payload_ref: Value::Null,
            request: request.clone(),
            result: result_payload.clone(),
        });
        let inline = serde_json::to_string(&envelope)?;
        if inline.len() <= HOOK_MAX_STDIN_BYTES {
            return Ok(HookPayloadArtifacts {
                stdin_json: inline,
                cleanup_paths: Vec::new(),
            });
        }

        let body = payload_body(&request, result_payload.as_ref());
        let body_text = serde_json::to_string(&body)?;
        let body_bytes = body_text.len();
        if payload_mode == HookPayloadMode::Full
            && body_bytes <= HOOK_PAYLOAD_REF_HARD_MAX_BYTES
            && let Ok(path) = self.write_payload_ref(&body_text, context)
        {
            let digest = Sha256::digest(body_text.as_bytes());
            let payload_ref = json!(PayloadRef {
                path: path.display().to_string(),
                bytes: body_bytes,
                payload_mode: payload_mode.as_str(),
                media_type: "application/json",
                digest_sha256: format!("sha256:{}", lower_hex(digest)),
            });
            let summary = overflow_summary("moved_to_payload_ref", body_bytes, None);
            let ref_envelope = envelope_value(EnvelopeValueInput {
                phase,
                hook,
                hook_index,
                call,
                context: &context_envelope,
                affected_paths: &affected_paths,
                payload_mode,
                failure_policy: hook.failure_policy.unwrap_or(self.settings.failure_policy),
                payload: json!({"inline": false, "status": "referenced"}),
                payload_ref,
                request: summary.clone(),
                result: result_payload.as_ref().map(|_| summary.clone()),
            });
            let stdin_json = serde_json::to_string(&ref_envelope)?;
            if stdin_json.len() <= HOOK_MAX_STDIN_BYTES {
                return Ok(HookPayloadArtifacts {
                    stdin_json,
                    cleanup_paths: vec![path],
                });
            }
            let _ = fs::remove_file(&path);
            if let Some(parent) = path.parent() {
                let _ = fs::remove_dir(parent);
            }
        }

        let summary = overflow_summary(
            "omitted_too_large",
            body_bytes,
            Some("payload exceeded hook stdin cap and could not be referenced"),
        );
        let omitted = envelope_value(EnvelopeValueInput {
            phase,
            hook,
            hook_index,
            call,
            context: &context_envelope,
            affected_paths: &affected_paths,
            payload_mode,
            failure_policy: hook.failure_policy.unwrap_or(self.settings.failure_policy),
            payload: json!({
                "inline": false,
                "status": "omitted_too_large",
                "original_bytes": body_bytes,
                "reason": "payload exceeded hook stdin cap and could not be referenced"
            }),
            payload_ref: Value::Null,
            request: summary.clone(),
            result: result_payload.as_ref().map(|_| summary),
        });
        Ok(HookPayloadArtifacts {
            stdin_json: serde_json::to_string(&omitted)?,
            cleanup_paths: Vec::new(),
        })
    }

    fn write_payload_ref(
        &self,
        body_text: &str,
        context: Option<&ToolDispatchContext>,
    ) -> anyhow::Result<PathBuf> {
        let root = payload_ref_root(context)
            .unwrap_or_else(|| std::env::temp_dir().join("magi-code-hook-payloads"));
        fs::create_dir_all(&root)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&root, fs::Permissions::from_mode(0o700))?;
        }
        let dir = root.join(uuid::Uuid::new_v4().to_string());
        fs::create_dir(&dir)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&dir, fs::Permissions::from_mode(0o700))?;
        }
        let canonical_root = root.canonicalize()?;
        let canonical_dir = dir.canonicalize()?;
        if !canonical_dir.starts_with(&canonical_root) {
            anyhow::bail!("hook payload ref directory escaped runtime root");
        }
        let path = canonical_dir.join("payload.json");
        crate::persistence::atomic_write_with_permissions(
            &path,
            body_text.as_bytes(),
            Some(0o600),
        )?;
        Ok(path.canonicalize()?)
    }
}

#[cfg(test)]
fn build_payload(
    cwd: &Path,
    phase: HookPhase,
    hook: &HookDefinition,
    call: &ToolCall,
    result: Option<&ToolResult>,
    settings: &HookSettings,
) -> Value {
    let payload_mode = hook.payload.unwrap_or(settings.payload);
    let request = request_payload(payload_mode, call);
    let result_payload = result.map(|result| result_payload(payload_mode, result));
    envelope_value(EnvelopeValueInput {
        phase,
        hook,
        hook_index: 0,
        call,
        context: &context_envelope(cwd, None),
        affected_paths: &affected_paths_for_call(cwd, call, HookPathPolicies::default()),
        payload_mode,
        failure_policy: hook.failure_policy.unwrap_or(settings.failure_policy),
        payload: json!({"inline": true, "status": "inline", "data": payload_body(&request, result_payload.as_ref())}),
        payload_ref: Value::Null,
        request,
        result: result_payload,
    })
}

fn request_payload(payload_mode: HookPayloadMode, call: &ToolCall) -> Value {
    match payload_mode {
        HookPayloadMode::Full => call.arguments.clone(),
        HookPayloadMode::Redacted => redact_json(&call.arguments, true),
    }
}

fn result_payload(payload_mode: HookPayloadMode, result: &ToolResult) -> Value {
    match payload_mode {
        HookPayloadMode::Full => {
            serde_json::to_value(result).unwrap_or_else(|_| json!({"error":"serialization failed"}))
        }
        HookPayloadMode::Redacted => json!({
            "tool_name": result.tool_name,
            "success": result.success,
            "content": "<redacted:tool-output>",
            "metadata": redact_json(&result.metadata, true),
        }),
    }
}

fn payload_body(request: &Value, result: Option<&Value>) -> Value {
    let mut body = json!({"request": request});
    if let Some(result) = result {
        body["result"] = result.clone();
    }
    body
}

struct EnvelopeValueInput<'a> {
    phase: HookPhase,
    hook: &'a HookDefinition,
    hook_index: usize,
    call: &'a ToolCall,
    context: &'a HookContextEnvelope,
    affected_paths: &'a [AffectedPath],
    payload_mode: HookPayloadMode,
    failure_policy: HookFailurePolicy,
    payload: Value,
    payload_ref: Value,
    request: Value,
    result: Option<Value>,
}

fn envelope_value(input: EnvelopeValueInput<'_>) -> Value {
    let mut envelope = json!({
        "schema": HOOK_SCHEMA,
        "schema_version": HOOK_SCHEMA_VERSION,
        "phase": input.phase.as_str(),
        "hook": {
            "label": input.hook.effective_label(),
            "index": input.hook_index,
            "failure_policy": input.failure_policy.as_str(),
            "payload_mode": input.payload_mode.as_str()
        },
        "tool": {"name": input.call.name, "call_id": input.call.id},
        "context": input.context,
        "affected_paths": input.affected_paths,
        "payload": input.payload,
        "payload_ref": input.payload_ref,
        "cwd": input.context.cwd,
        "payload_mode": input.payload_mode.as_str(),
        "request": input.request,
    });
    if let Some(result) = input.result {
        envelope["result"] = result;
    }
    envelope
}

fn context_envelope(cwd: &Path, context: Option<&ToolDispatchContext>) -> HookContextEnvelope {
    let metadata = context.map(|context| &context.hook_context);
    HookContextEnvelope {
        cwd: cwd.display().to_string(),
        session_id: metadata.and_then(|metadata| metadata.session_id.clone()),
        session_path: metadata
            .and_then(|metadata| metadata.session_path.as_ref())
            .map(|path| path.display().to_string()),
        provider_id: metadata.and_then(|metadata| metadata.provider_id.clone()),
        model_id: metadata.and_then(|metadata| metadata.model_id.clone()),
        agent_id: metadata.and_then(|metadata| metadata.agent_id.clone()),
        invocation_mode: metadata
            .map(|metadata| metadata.invocation_mode.as_str().to_string())
            .unwrap_or_else(|| "print".to_string()),
        turn_id: metadata.and_then(|metadata| metadata.turn_id.clone()),
        message_id: metadata.and_then(|metadata| metadata.message_id.clone()),
        subagent: metadata.is_some_and(|metadata| metadata.subagent),
        timestamp: chrono::Utc::now().to_rfc3339(),
    }
}

fn payload_ref_root(context: Option<&ToolDispatchContext>) -> Option<PathBuf> {
    let metadata = &context?.hook_context;
    let session_path = metadata.session_path.as_ref()?;
    let session_dir = session_path.parent()?;
    let session_id = metadata.session_id.as_deref().unwrap_or("no-session");
    Some(session_dir.join("hook-payloads").join(session_id))
}

fn overflow_summary(status: &str, original_bytes: usize, reason: Option<&str>) -> Value {
    let mut summary = json!({
        "status": status,
        "original_bytes": original_bytes,
        "omitted_fields": ["request", "result"]
    });
    if let Some(reason) = reason {
        summary["reason"] = json!(reason);
    }
    summary
}

fn affected_paths_for_call(
    cwd: &Path,
    call: &ToolCall,
    policies: HookPathPolicies,
) -> Vec<AffectedPath> {
    let Some(source) = affected_path_source(call.name.as_str(), policies) else {
        return Vec::new();
    };
    let Some(raw_path) = call.arguments.get("path").and_then(Value::as_str) else {
        return Vec::new();
    };
    normalize_affected_path(cwd, raw_path, source.resolution)
        .map(|path| AffectedPath {
            path,
            kind: source.kind,
            source: source.source,
        })
        .into_iter()
        .take(MAX_AFFECTED_PATHS)
        .collect()
}

#[derive(Debug, Clone, Copy)]
struct AffectedPathSource {
    kind: &'static str,
    source: &'static str,
    resolution: AffectedPathResolution,
}

#[derive(Debug, Clone, Copy)]
enum AffectedPathResolution {
    Existing { allow_absolute_paths: bool },
    Write { allow_absolute_paths: bool },
}

fn affected_path_source(tool_name: &str, policies: HookPathPolicies) -> Option<AffectedPathSource> {
    match tool_name {
        "read" => Some(AffectedPathSource {
            kind: "read_target",
            source: "request.path",
            resolution: AffectedPathResolution::Existing {
                allow_absolute_paths: policies.read_absolute_paths,
            },
        }),
        "ffgrep" => Some(AffectedPathSource {
            kind: "read_target",
            source: "request.path",
            resolution: AffectedPathResolution::Existing {
                allow_absolute_paths: policies.ffgrep_absolute_paths,
            },
        }),
        "fffind" => Some(AffectedPathSource {
            kind: "read_target",
            source: "request.path",
            resolution: AffectedPathResolution::Existing {
                allow_absolute_paths: policies.fffind_absolute_paths,
            },
        }),
        "write" => Some(AffectedPathSource {
            kind: "write_target",
            source: "request.path",
            resolution: AffectedPathResolution::Write {
                allow_absolute_paths: policies.write_absolute_paths,
            },
        }),
        "edit" => Some(AffectedPathSource {
            kind: "edit_target",
            source: "request.path",
            resolution: AffectedPathResolution::Existing {
                allow_absolute_paths: policies.edit_absolute_paths,
            },
        }),
        _ => None,
    }
}

fn normalize_affected_path(
    cwd: &Path,
    raw_path: &str,
    resolution: AffectedPathResolution,
) -> Option<String> {
    if raw_path.trim().is_empty() || raw_path.chars().count() > MAX_AFFECTED_PATH_CHARS {
        return None;
    }
    let cwd = cwd.canonicalize().ok()?;
    let user_path = Path::new(raw_path);
    let is_absolute = user_path.is_absolute();
    let candidate = if is_absolute {
        user_path.to_path_buf()
    } else {
        cwd.join(user_path)
    };
    match resolution {
        AffectedPathResolution::Existing {
            allow_absolute_paths,
        } => normalize_existing_affected_path(&cwd, &candidate, is_absolute, allow_absolute_paths),
        AffectedPathResolution::Write {
            allow_absolute_paths,
        } => normalize_write_affected_path(&cwd, &candidate, is_absolute, allow_absolute_paths),
    }
}

fn normalize_existing_affected_path(
    cwd: &Path,
    candidate: &Path,
    is_absolute: bool,
    allow_absolute_paths: bool,
) -> Option<String> {
    let canonical = candidate.canonicalize().ok()?;
    if (!is_absolute || !allow_absolute_paths) && !canonical.starts_with(cwd) {
        return None;
    }
    Some(display_affected_path(cwd, &canonical, is_absolute))
}

fn normalize_write_affected_path(
    cwd: &Path,
    candidate: &Path,
    is_absolute: bool,
    allow_absolute_paths: bool,
) -> Option<String> {
    let allow_absolute = is_absolute && allow_absolute_paths;
    if fs::symlink_metadata(candidate)
        .map(|metadata| metadata.file_type().is_symlink())
        .unwrap_or(false)
    {
        return None;
    }
    if let Ok(canonical) = candidate.canonicalize() {
        if !allow_absolute && !canonical.starts_with(cwd) {
            return None;
        }
        return Some(display_affected_path(cwd, &canonical, is_absolute));
    }

    let normalized = lexical_normalize(candidate);
    if !allow_absolute && !normalized.starts_with(cwd) {
        return None;
    }
    let parent = normalized.parent()?;
    let existing_parent = nearest_existing_ancestor(parent).ok()?;
    let parent_canonical = existing_parent.canonicalize().ok()?;
    if !allow_absolute && !parent_canonical.starts_with(cwd) {
        return None;
    }
    Some(display_affected_path(cwd, &normalized, is_absolute))
}

fn display_affected_path(cwd: &Path, path: &Path, was_absolute: bool) -> String {
    if was_absolute {
        return path.display().to_string();
    }
    path.strip_prefix(cwd)
        .ok()
        .map(|relative| {
            let text = relative.display().to_string();
            if text.is_empty() {
                ".".to_string()
            } else {
                text
            }
        })
        .unwrap_or_else(|| path.display().to_string())
}

fn nearest_existing_ancestor(path: &Path) -> anyhow::Result<PathBuf> {
    let mut cursor = path;
    loop {
        if cursor.exists() {
            return Ok(cursor.to_path_buf());
        }
        cursor = cursor
            .parent()
            .ok_or_else(|| anyhow::anyhow!("no existing ancestor for '{}'", path.display()))?;
    }
}

fn lexical_normalize(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                normalized.pop();
            }
            other => normalized.push(other.as_os_str()),
        }
    }
    normalized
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
    use crate::{
        config::{HookDefinition, HookFailurePolicy, HookPayloadMode, HookSettings},
        tools::{ToolResultDisplay, ToolSettings},
    };
    use std::fs;

    fn call(name: &str, arguments: Value) -> ToolCall {
        ToolCall {
            id: "call_1".to_string(),
            name: name.to_string(),
            arguments,
        }
    }

    fn affected_path_values(
        cwd: &Path,
        tool_name: &str,
        path: &Path,
        policies: HookPathPolicies,
    ) -> Value {
        serde_json::to_value(affected_paths_for_call(
            cwd,
            &call(tool_name, json!({"path": path.display().to_string()})),
            policies,
        ))
        .unwrap()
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

    fn result() -> ToolResult {
        ToolResult {
            tool_name: "read".to_string(),
            success: true,
            content: "tool output".to_string(),
            metadata: json!({}),
            display: ToolResultDisplay::default(),
        }
    }

    fn write_stdout_hook(temp: &tempfile::TempDir, stdout: &str) {
        fs::write(temp.path().join("hook.out"), stdout).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn provider_context_injection_parses_enabled_after_hook_stdout() {
        let temp = tempfile::TempDir::new().unwrap();
        write_stdout_hook(
            &temp,
            r#"{"context_items":[{"role":"user","content":"memory note"},{"role":"user","content":"second"}]}"#,
        );
        let runtime = HookRuntime::new(
            temp.path(),
            HookSettings {
                enabled: true,
                provider_context_injection: true,
                after_tool: vec![HookDefinition {
                    label: Some("memory".into()),
                    command: "cat hook.out".into(),
                    ..HookDefinition::default()
                }],
                ..HookSettings::default()
            },
            true,
        )
        .unwrap();
        let context = ToolDispatchContext::new(Some(ActivityId::new("call_1")), None);

        let outcome =
            runtime.run_after_with_activity(&call("read", json!({})), &result(), &context);

        assert_eq!(outcome.context_items.len(), 2);
        assert_eq!(
            outcome.context_injection_records[0].status.as_str(),
            "success"
        );
        assert!(matches!(
            &outcome.context_items[0],
            ProviderConversationItem::Message(message)
                if message.role == crate::providers::MessageRole::User
                    && message.content == "memory note"
        ));
    }

    #[cfg(unix)]
    #[test]
    fn provider_context_injection_after_hook_fail_policy_records_hook_failed_without_context() {
        let temp = tempfile::TempDir::new().unwrap();
        write_stdout_hook(
            &temp,
            r#"{"context_items":[{"role":"user","content":"must not inject"}]}"#,
        );
        let runtime = HookRuntime::new(
            temp.path(),
            HookSettings {
                enabled: true,
                provider_context_injection: true,
                after_tool: vec![HookDefinition {
                    label: Some("strict-memory".into()),
                    command: "cat hook.out; exit 9".into(),
                    failure_policy: Some(HookFailurePolicy::Fail),
                    ..HookDefinition::default()
                }],
                ..HookSettings::default()
            },
            true,
        )
        .unwrap();
        let context = ToolDispatchContext::new(Some(ActivityId::new("call_1")), None);

        let outcome =
            runtime.run_after_with_activity(&call("read", json!({})), &result(), &context);

        assert!(matches!(outcome.action, HookAction::Fail(_)));
        assert!(outcome.context_items.is_empty());
        assert_eq!(outcome.context_injection_records.len(), 1);
        assert_eq!(
            outcome.context_injection_records[0].status.as_str(),
            "hook_failed"
        );
    }

    #[cfg(unix)]
    #[test]
    fn provider_context_injection_after_hook_preflight_records_hook_failed_without_context() {
        let temp = tempfile::TempDir::new().unwrap();
        let runtime = HookRuntime::new(
            temp.path(),
            HookSettings {
                enabled: true,
                provider_context_injection: true,
                after_tool: vec![HookDefinition {
                    label: Some("escape".into()),
                    command: "printf '{\"context_items\":[{\"role\":\"user\",\"content\":\"must not inject\"}]}' > ../outside".into(),
                    failure_policy: Some(HookFailurePolicy::Fail),
                    ..HookDefinition::default()
                }],
                ..HookSettings::default()
            },
            true,
        )
        .unwrap();
        let context = ToolDispatchContext::new(Some(ActivityId::new("call_1")), None);

        let outcome =
            runtime.run_after_with_activity(&call("read", json!({})), &result(), &context);

        assert!(matches!(outcome.action, HookAction::Fail(_)));
        assert!(outcome.context_items.is_empty());
        assert_eq!(outcome.context_injection_records.len(), 1);
        assert_eq!(
            outcome.context_injection_records[0].status.as_str(),
            "hook_failed"
        );
    }

    #[cfg(unix)]
    #[test]
    fn provider_context_injection_respects_default_and_configured_byte_limits() {
        let exact_default = "x".repeat(4096);
        let default_json =
            serde_json::json!({"context_items":[{"role":"user","content":exact_default}]})
                .to_string();
        let parsed_default = parse_provider_context_stdout(&default_json, 4096);
        assert_eq!(parsed_default.status.as_str(), "success");
        assert_eq!(parsed_default.byte_count, 4096);

        let temp = tempfile::TempDir::new().unwrap();
        write_stdout_hook(&temp, &default_json);
        let runtime = HookRuntime::new(
            temp.path(),
            HookSettings {
                enabled: true,
                provider_context_injection: true,
                stdout_max_bytes: 8192,
                after_tool: vec![HookDefinition {
                    command: "cat hook.out".into(),
                    ..HookDefinition::default()
                }],
                ..HookSettings::default()
            },
            true,
        )
        .unwrap();
        let context = ToolDispatchContext::new(Some(ActivityId::new("call_1")), None);
        let outcome =
            runtime.run_after_with_activity(&call("read", json!({})), &result(), &context);
        assert_eq!(outcome.context_items.len(), 1);
        assert_eq!(outcome.context_injection_records[0].byte_count, 4096);

        let exact_configured = "y".repeat(16384);
        let configured_json =
            serde_json::json!({"context_items":[{"role":"user","content":exact_configured}]})
                .to_string();
        let parsed_configured = parse_provider_context_stdout(&configured_json, 16384);
        assert_eq!(parsed_configured.status.as_str(), "success");
        assert_eq!(parsed_configured.byte_count, 16384);

        write_stdout_hook(&temp, &configured_json);
        let runtime = HookRuntime::new(
            temp.path(),
            HookSettings {
                enabled: true,
                provider_context_injection: true,
                provider_context_max_bytes: 16384,
                stdout_max_bytes: 32768,
                after_tool: vec![HookDefinition {
                    command: "cat hook.out".into(),
                    ..HookDefinition::default()
                }],
                ..HookSettings::default()
            },
            true,
        )
        .unwrap();
        let outcome =
            runtime.run_after_with_activity(&call("read", json!({})), &result(), &context);
        assert_eq!(outcome.context_items.len(), 1);
        assert_eq!(outcome.context_injection_records[0].byte_count, 16384);
    }

    #[cfg(unix)]
    #[test]
    fn provider_context_injection_ignores_disabled_and_before_hooks() {
        let temp = tempfile::TempDir::new().unwrap();
        write_stdout_hook(
            &temp,
            r#"{"context_items":[{"role":"user","content":"hidden"}]}"#,
        );
        let runtime = HookRuntime::new(
            temp.path(),
            HookSettings {
                enabled: true,
                provider_context_injection: false,
                before_tool: vec![HookDefinition {
                    command: "cat hook.out".into(),
                    provider_context_injection: Some(true),
                    ..HookDefinition::default()
                }],
                after_tool: vec![HookDefinition {
                    command: "cat hook.out".into(),
                    ..HookDefinition::default()
                }],
                ..HookSettings::default()
            },
            true,
        )
        .unwrap();
        let context = ToolDispatchContext::new(Some(ActivityId::new("call_1")), None);

        let before = runtime.run_before(&call("read", json!({})));
        let after = runtime.run_after_with_activity(&call("read", json!({})), &result(), &context);

        assert!(before.context_items.is_empty());
        assert!(before.context_injection_records.is_empty());
        assert!(after.context_items.is_empty());
        assert!(after.context_injection_records.is_empty());
    }

    #[test]
    fn provider_context_parser_rejects_invalid_shapes_all_or_nothing() {
        for (stdout, status) in [
            ("not json", "invalid_json"),
            (r#"{"context_items":{}}"#, "invalid_shape"),
            (
                r#"{"context_items":[{"role":"assistant","content":"x"}]}"#,
                "unsupported_role",
            ),
            (
                r#"{"context_items":[{"role":"user","content":""}]}"#,
                "empty_content",
            ),
            (
                r#"{"context_items":[{"role":"user","content":"ok"},{"role":"user","content":7}]}"#,
                "invalid_shape",
            ),
        ] {
            let parsed = parse_provider_context_stdout(stdout, 100);
            assert_eq!(parsed.status.as_str(), status);
            assert!(parsed.items.is_empty());
        }

        let over = parse_provider_context_stdout(
            r#"{"context_items":[{"role":"user","content":"éé"}]}"#,
            3,
        );
        assert_eq!(over.status.as_str(), "over_limit");
        assert_eq!(over.byte_count, 4);
    }

    #[test]
    fn context_injection_audit_payload_uses_allowlisted_keys_only() {
        let call = call("bash", json!({"command":"echo sk-secret123456789"}));
        let hook = HookDefinition {
            label: Some("secret sk-secret123456789".into()),
            command: "cat hook.out".into(),
            ..HookDefinition::default()
        };
        let record = HookContextInjectionRecord::new(HookContextInjectionRecordInput {
            phase: HookPhase::After,
            call: &call,
            hook: &hook,
            hook_index: 0,
            status: HookContextInjectionStatus::Success,
            item_count: 1,
            byte_count: 4,
            max_bytes: 4096,
        });
        let payload = record.to_session_payload();
        let mut keys = payload
            .as_object()
            .unwrap()
            .keys()
            .cloned()
            .collect::<Vec<_>>();
        keys.sort();

        assert_eq!(
            keys,
            vec![
                "byte_count",
                "hook_index",
                "injection_id",
                "item_count",
                "label",
                "max_bytes",
                "phase",
                "schema_version",
                "status",
                "target_tool",
                "tool_call_id",
            ]
        );
        assert!(!payload.to_string().contains("sk-secret"));
        assert_eq!(payload["tool_call_id"], "call_1");
        assert_eq!(payload["injection_id"], "after_tool:call_1:0");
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
    fn versioned_payload_includes_context_and_affected_paths() {
        let settings = HookSettings::default();
        let hook = HookDefinition {
            label: Some("audit".into()),
            command: "true".into(),
            ..HookDefinition::default()
        };
        let payload = build_payload(
            Path::new("/tmp"),
            HookPhase::Before,
            &hook,
            &call("write", json!({"path":"notes.txt","content":"hello"})),
            None,
            &settings,
        );

        assert_eq!(payload["schema"], HOOK_SCHEMA);
        assert_eq!(payload["schema_version"], HOOK_SCHEMA_VERSION);
        assert_eq!(payload["context"]["invocation_mode"], "print");
        assert_eq!(payload["context"]["subagent"], false);
        assert_eq!(payload["affected_paths"][0]["path"], "notes.txt");
        assert_eq!(payload["affected_paths"][0]["kind"], "write_target");
        assert_eq!(payload["affected_paths"][0]["source"], "request.path");
        assert_eq!(payload["payload"]["status"], "inline");
        assert!(payload["payload_ref"].is_null());
        assert_eq!(payload["request"]["content"]["redacted"], true);
    }

    #[test]
    fn affected_paths_are_allowlisted_and_do_not_parse_bash() {
        let temp = tempfile::TempDir::new().unwrap();
        fs::write(temp.path().join("file.txt"), "hello").unwrap();
        let settings = HookSettings::default();
        let hook = HookDefinition {
            label: Some("audit".into()),
            command: "true".into(),
            ..HookDefinition::default()
        };
        let read_payload = build_payload(
            temp.path(),
            HookPhase::Before,
            &hook,
            &call("read", json!({"path":"file.txt"})),
            None,
            &settings,
        );
        assert_eq!(read_payload["affected_paths"][0]["kind"], "read_target");

        let fffind_payload = build_payload(
            temp.path(),
            HookPhase::Before,
            &hook,
            &call("fffind", json!({"query":"file", "path":"."})),
            None,
            &settings,
        );
        assert_eq!(fffind_payload["affected_paths"][0]["kind"], "read_target");
        assert_eq!(
            fffind_payload["affected_paths"][0]["source"],
            "request.path"
        );

        let bash_payload = build_payload(
            temp.path(),
            HookPhase::Before,
            &hook,
            &call("bash", json!({"command":"cat file.txt"})),
            None,
            &settings,
        );
        assert!(
            bash_payload["affected_paths"]
                .as_array()
                .unwrap()
                .is_empty()
        );

        let escape_payload = build_payload(
            temp.path(),
            HookPhase::Before,
            &hook,
            &call("write", json!({"path":"../outside.txt","content":"x"})),
            None,
            &settings,
        );
        assert!(
            escape_payload["affected_paths"]
                .as_array()
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn affected_paths_include_allowed_absolute_tool_paths() {
        let temp = tempfile::TempDir::new().unwrap();
        let cwd = temp.path().join("cwd");
        let outside = temp.path().join("outside");
        fs::create_dir_all(&cwd).unwrap();
        fs::create_dir_all(&outside).unwrap();
        let read_target = outside.join("read.txt");
        let edit_target = outside.join("edit.txt");
        fs::write(&read_target, "read").unwrap();
        fs::write(&edit_target, "old").unwrap();

        let policies = HookPathPolicies::default();
        let read_paths = affected_path_values(&cwd, "read", &read_target, policies);
        let ffgrep_paths = affected_path_values(&cwd, "ffgrep", &outside, policies);
        let fffind_paths = affected_path_values(&cwd, "fffind", &outside, policies);
        let write_paths = affected_path_values(&cwd, "write", &outside.join("new.txt"), policies);
        let edit_paths = affected_path_values(&cwd, "edit", &edit_target, policies);

        assert_eq!(
            read_paths[0]["path"],
            read_target.canonicalize().unwrap().display().to_string()
        );
        assert_eq!(
            ffgrep_paths[0]["path"],
            outside.canonicalize().unwrap().display().to_string()
        );
        assert_eq!(
            fffind_paths[0]["path"],
            outside.canonicalize().unwrap().display().to_string()
        );
        assert_eq!(
            write_paths[0]["path"],
            outside.join("new.txt").display().to_string()
        );
        assert_eq!(
            edit_paths[0]["path"],
            edit_target.canonicalize().unwrap().display().to_string()
        );
        assert_eq!(write_paths[0]["kind"], "write_target");
        assert_eq!(edit_paths[0]["kind"], "edit_target");
    }

    #[test]
    fn affected_paths_omit_disallowed_absolute_tool_paths() {
        let temp = tempfile::TempDir::new().unwrap();
        let cwd = temp.path().join("cwd");
        let outside = temp.path().join("outside");
        fs::create_dir_all(&cwd).unwrap();
        fs::create_dir_all(&outside).unwrap();
        let read_target = outside.join("read.txt");
        let edit_target = outside.join("edit.txt");
        fs::write(&read_target, "read").unwrap();
        fs::write(&edit_target, "old").unwrap();
        let policies = HookPathPolicies {
            read_absolute_paths: false,
            edit_absolute_paths: false,
            write_absolute_paths: false,
            ffgrep_absolute_paths: false,
            fffind_absolute_paths: false,
        };

        assert!(affected_path_values(&cwd, "read", &read_target, policies)[0].is_null());
        assert!(affected_path_values(&cwd, "ffgrep", &outside, policies)[0].is_null());
        assert!(affected_path_values(&cwd, "fffind", &outside, policies)[0].is_null());
        assert!(
            affected_path_values(&cwd, "write", &outside.join("new.txt"), policies)[0].is_null()
        );
        assert!(affected_path_values(&cwd, "edit", &edit_target, policies)[0].is_null());
    }

    #[cfg(unix)]
    #[test]
    fn affected_paths_omit_targets_under_symlink_parent_escape() {
        use std::os::unix::fs::symlink;

        let temp = tempfile::TempDir::new().unwrap();
        let cwd = temp.path().join("cwd");
        let outside = temp.path().join("outside");
        fs::create_dir_all(&cwd).unwrap();
        fs::create_dir_all(&outside).unwrap();
        fs::write(outside.join("edit.txt"), "old").unwrap();
        symlink(&outside, cwd.join("link")).unwrap();
        let policies = HookPathPolicies {
            edit_absolute_paths: false,
            write_absolute_paths: false,
            ..HookPathPolicies::default()
        };

        let write_paths = affected_path_values(&cwd, "write", Path::new("link/new.txt"), policies);
        let edit_paths = affected_path_values(&cwd, "edit", Path::new("link/edit.txt"), policies);

        assert!(write_paths.as_array().unwrap().is_empty());
        assert!(edit_paths.as_array().unwrap().is_empty());
    }

    #[test]
    fn affected_paths_omit_non_existing_edit_targets() {
        let temp = tempfile::TempDir::new().unwrap();
        let cwd = temp.path().join("cwd");
        fs::create_dir_all(&cwd).unwrap();

        let paths = affected_path_values(
            &cwd,
            "edit",
            Path::new("missing.txt"),
            HookPathPolicies::default(),
        );

        assert!(paths.as_array().unwrap().is_empty());
    }

    #[test]
    fn hook_runtime_uses_caller_tool_path_options_for_affected_paths() {
        let temp = tempfile::TempDir::new().unwrap();
        let cwd = temp.path().join("cwd");
        let outside = temp.path().join("outside");
        fs::create_dir_all(&cwd).unwrap();
        fs::create_dir_all(&outside).unwrap();
        let target = outside.join("file.txt");
        fs::write(&target, "outside").unwrap();
        let settings = HookSettings {
            enabled: true,
            before_tool: vec![HookDefinition {
                label: Some("capture".into()),
                command: "cat > hook.json".into(),
                include_tools: vec!["read".into()],
                ..HookDefinition::default()
            }],
            ..HookSettings::default()
        };
        let mut tool_settings = ToolSettings::default();
        tool_settings.read.absolute_paths = false;
        let runtime = HookRuntime::new_with_tool_settings(&cwd, settings, &tool_settings).unwrap();

        let outcome =
            runtime.run_before(&call("read", json!({"path": target.display().to_string()})));

        assert!(matches!(outcome.action, HookAction::Continue));
        let written = fs::read_to_string(cwd.join("hook.json")).unwrap();
        let payload: Value = serde_json::from_str(&written).unwrap();
        assert!(payload["affected_paths"].as_array().unwrap().is_empty());
    }

    #[test]
    fn explicit_hook_context_serializes_metadata() {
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
        let mut hook_context =
            crate::output::HookContextMetadata::new(crate::output::InvocationMode::MissionControl);
        hook_context.session_id = Some("session-1".into());
        hook_context.session_path = Some(temp.path().join("sessions/session-1.jsonl"));
        hook_context.provider_id = Some("provider-a".into());
        hook_context.model_id = Some("model-a".into());
        hook_context.agent_id = Some("tars".into());
        hook_context.turn_id = Some("turn-7".into());
        hook_context.message_id = Some("message-9".into());
        let context = ToolDispatchContext::new_with_hook_context(
            Some(ActivityId::new("tool-parent")),
            None,
            hook_context,
        );

        let outcome =
            runtime.run_before_with_activity(&call("read", json!({"path":"file.txt"})), &context);

        assert!(matches!(outcome.action, HookAction::Continue));
        let written = fs::read_to_string(temp.path().join("hook.json")).unwrap();
        let payload: Value = serde_json::from_str(&written).unwrap();
        assert_eq!(payload["context"]["session_id"], "session-1");
        assert_eq!(payload["context"]["provider_id"], "provider-a");
        assert_eq!(payload["context"]["model_id"], "model-a");
        assert_eq!(payload["context"]["agent_id"], "tars");
        assert_eq!(payload["context"]["invocation_mode"], "mission_control");
        assert_eq!(payload["context"]["turn_id"], "turn-7");
        assert_eq!(payload["context"]["message_id"], "message-9");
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
    fn oversized_full_payload_uses_payload_ref_and_spawns_hook() {
        let temp = tempfile::TempDir::new().unwrap();
        let settings = HookSettings {
            enabled: true,
            payload: HookPayloadMode::Full,
            before_tool: vec![HookDefinition {
                label: Some("large".into()),
                command: "cat > hook.json".into(),
                failure_policy: Some(HookFailurePolicy::Warn),
                ..HookDefinition::default()
            }],
            ..HookSettings::default()
        };
        let runtime = HookRuntime::new(temp.path(), settings, true).unwrap();
        let large = "x".repeat(HOOK_MAX_STDIN_BYTES + 1);
        let outcome =
            runtime.run_before(&call("write", json!({"path":"file.txt","content":large})));

        assert!(matches!(outcome.action, HookAction::Continue));
        assert!(outcome.diagnostics.is_empty());
        let written = fs::read_to_string(temp.path().join("hook.json")).unwrap();
        assert!(written.len() < HOOK_MAX_STDIN_BYTES);
        assert!(!written.contains(&"x".repeat(128)));
        let payload: Value = serde_json::from_str(&written).unwrap();
        assert_eq!(payload["payload"]["status"], "referenced");
        let ref_path = payload["payload_ref"]["path"].as_str().unwrap();
        assert!(ref_path.contains("magi-code-hook-payloads"));
        assert!(!Path::new(ref_path).exists());
        assert_eq!(payload["request"]["status"], "moved_to_payload_ref");
        assert!(
            payload["request"]["original_bytes"].as_u64().unwrap() > HOOK_MAX_STDIN_BYTES as u64
        );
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

    // --- after_assistant / after_reasoning phase tests ---

    fn message_hook_settings(
        phase: &str,
        command: &str,
        injection: bool,
        failure_policy: Option<HookFailurePolicy>,
    ) -> HookSettings {
        let mut settings = HookSettings {
            enabled: true,
            provider_context_injection: injection,
            ..HookSettings::default()
        };
        let hook = HookDefinition {
            label: Some(format!("{phase}-memory")),
            command: command.to_string(),
            failure_policy,
            ..HookDefinition::default()
        };
        match phase {
            "after_assistant" => settings.after_assistant = vec![hook],
            "after_reasoning" => settings.after_reasoning = vec![hook],
            _ => {}
        }
        settings
    }

    #[cfg(unix)]
    #[test]
    fn after_assistant_hook_fires_and_records_lifecycle() {
        let temp = tempfile::TempDir::new().unwrap();
        let runtime = HookRuntime::new(
            temp.path(),
            message_hook_settings("after_assistant", "true", false, None),
            true,
        )
        .unwrap();
        let context = ToolDispatchContext::new(Some(ActivityId::new("msg_1")), None);

        let outcome = runtime.run_after_assistant("msg_1", "hello world", &context);

        assert!(matches!(outcome.action, HookAction::Continue));
        assert_eq!(outcome.lifecycle_records.len(), 2);
        assert_eq!(outcome.lifecycle_records[0].status.as_str(), "started");
        assert_eq!(outcome.lifecycle_records[1].status.as_str(), "success");
        assert_eq!(
            outcome.lifecycle_records[0].phase.as_str(),
            "after_assistant"
        );
        assert_eq!(outcome.lifecycle_records[0].target_tool, "assistant");
        assert!(outcome.lifecycle_records[0].target_ran);
        assert!(outcome.context_items.is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn after_reasoning_hook_fires_and_records_lifecycle() {
        let temp = tempfile::TempDir::new().unwrap();
        let runtime = HookRuntime::new(
            temp.path(),
            message_hook_settings("after_reasoning", "true", false, None),
            true,
        )
        .unwrap();
        let context = ToolDispatchContext::new(Some(ActivityId::new("reasoning_1")), None);

        let outcome = runtime.run_after_reasoning("reasoning_1", "thinking...", &context);

        assert!(matches!(outcome.action, HookAction::Continue));
        assert_eq!(outcome.lifecycle_records.len(), 2);
        assert_eq!(
            outcome.lifecycle_records[0].phase.as_str(),
            "after_reasoning"
        );
        assert_eq!(outcome.lifecycle_records[0].target_tool, "reasoning");
        assert!(outcome.lifecycle_records[0].target_ran);
    }

    #[cfg(unix)]
    #[test]
    fn after_assistant_hook_injects_provider_context() {
        let temp = tempfile::TempDir::new().unwrap();
        write_stdout_hook(
            &temp,
            r#"{"context_items":[{"role":"user","content":"memory note"}]}"#,
        );
        let runtime = HookRuntime::new(
            temp.path(),
            message_hook_settings("after_assistant", "cat hook.out", true, None),
            true,
        )
        .unwrap();
        let context = ToolDispatchContext::new(Some(ActivityId::new("msg_1")), None);

        let outcome = runtime.run_after_assistant("msg_1", "assistant text", &context);

        assert_eq!(outcome.context_items.len(), 1);
        assert_eq!(
            outcome.context_injection_records[0].status.as_str(),
            "success"
        );
        assert!(matches!(
            &outcome.context_items[0],
            ProviderConversationItem::Message(message)
                if message.content == "memory note"
        ));
    }

    #[cfg(unix)]
    #[test]
    fn after_reasoning_hook_injects_provider_context() {
        let temp = tempfile::TempDir::new().unwrap();
        write_stdout_hook(
            &temp,
            r#"{"context_items":[{"role":"user","content":"steer here"}]}"#,
        );
        let runtime = HookRuntime::new(
            temp.path(),
            message_hook_settings("after_reasoning", "cat hook.out", true, None),
            true,
        )
        .unwrap();
        let context = ToolDispatchContext::new(Some(ActivityId::new("reasoning_1")), None);

        let outcome = runtime.run_after_reasoning("reasoning_1", "thinking", &context);

        assert_eq!(outcome.context_items.len(), 1);
        assert_eq!(
            outcome.context_injection_records[0].status.as_str(),
            "success"
        );
    }

    #[cfg(unix)]
    #[test]
    fn after_assistant_hook_without_injection_backward_compat() {
        let temp = tempfile::TempDir::new().unwrap();
        write_stdout_hook(
            &temp,
            r#"{"context_items":[{"role":"user","content":"not injected"}]}"#,
        );
        let runtime = HookRuntime::new(
            temp.path(),
            message_hook_settings("after_assistant", "cat hook.out", false, None),
            true,
        )
        .unwrap();
        let context = ToolDispatchContext::new(Some(ActivityId::new("msg_1")), None);

        let outcome = runtime.run_after_assistant("msg_1", "text", &context);

        assert!(outcome.context_items.is_empty());
        assert!(outcome.context_injection_records.is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn after_assistant_hook_fail_policy_fails_and_records_hook_failed() {
        let temp = tempfile::TempDir::new().unwrap();
        write_stdout_hook(
            &temp,
            r#"{"context_items":[{"role":"user","content":"must not inject"}]}"#,
        );
        let runtime = HookRuntime::new(
            temp.path(),
            message_hook_settings(
                "after_assistant",
                "cat hook.out; exit 9",
                true,
                Some(HookFailurePolicy::Fail),
            ),
            true,
        )
        .unwrap();
        let context = ToolDispatchContext::new(Some(ActivityId::new("msg_1")), None);

        let outcome = runtime.run_after_assistant("msg_1", "text", &context);

        assert!(matches!(outcome.action, HookAction::Fail(_)));
        assert!(outcome.context_items.is_empty());
        assert_eq!(
            outcome.context_injection_records[0].status.as_str(),
            "hook_failed"
        );
    }

    #[test]
    fn message_phase_hooks_ignore_include_tools_filter() {
        let settings = HookSettings {
            enabled: true,
            after_assistant: vec![HookDefinition {
                label: Some("no-filter".into()),
                command: "true".into(),
                include_tools: vec!["irrelevant".into()],
                ..HookDefinition::default()
            }],
            ..HookSettings::default()
        };
        assert!(!HookPhase::AfterAssistant.uses_tool_filter());
        assert!(!HookPhase::AfterReasoning.uses_tool_filter());
        assert!(HookPhase::Before.uses_tool_filter());
        assert!(HookPhase::After.uses_tool_filter());
        assert!(!settings.is_default());
    }

    #[test]
    fn config_rejects_block_failure_policy_for_after_assistant() {
        let json =
            r#"{"enabled":true,"after_assistant":[{"command":"true","failure_policy":"block"}]}"#;
        let result: Result<HookSettings, _> = serde_json::from_str(json);
        let err = result.unwrap_err().to_string();
        assert!(err.contains("block"));
    }

    #[test]
    fn config_rejects_block_failure_policy_for_after_reasoning() {
        let json =
            r#"{"enabled":true,"after_reasoning":[{"command":"true","failure_policy":"block"}]}"#;
        let result: Result<HookSettings, _> = serde_json::from_str(json);
        let err = result.unwrap_err().to_string();
        assert!(err.contains("block"));
    }

    #[test]
    fn config_accepts_after_assistant_and_after_reasoning_arrays() {
        let json = r#"{"enabled":true,"after_assistant":[{"command":"true"}],"after_reasoning":[{"command":"true","provider_context_injection":true}]}"#;
        let settings: HookSettings = serde_json::from_str(json).unwrap();
        assert_eq!(settings.after_assistant.len(), 1);
        assert_eq!(settings.after_reasoning.len(), 1);
        assert!(
            settings.after_reasoning[0]
                .provider_context_injection
                .unwrap_or(false)
        );
    }

    #[test]
    fn is_inert_false_when_only_message_phase_hooks_configured() {
        let settings = HookSettings {
            enabled: true,
            after_assistant: vec![HookDefinition {
                command: "true".into(),
                ..HookDefinition::default()
            }],
            ..HookSettings::default()
        };
        let temp = tempfile::TempDir::new().unwrap();
        let runtime = HookRuntime::new(temp.path(), settings, true).unwrap();
        assert!(!runtime.is_inert());
    }
}
