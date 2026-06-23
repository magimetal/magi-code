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

struct HookFailureInput<'a> {
    phase: HookPhase,
    call: &'a ToolCall,
    hook: &'a HookDefinition,
    hook_index: usize,
    started_record: &'a HookLifecycleRecord,
    activity: &'a Option<HookActivityTarget>,
    diagnostics: &'a mut Vec<HookDiagnostic>,
    lifecycle_records: &'a mut Vec<HookLifecycleRecord>,
    context_items: &'a mut Vec<ProviderConversationItem>,
    context_injection_records: &'a mut Vec<HookContextInjectionRecord>,
    category: HookFailureCategory,
    detail: String,
    elapsed_ms: Option<u128>,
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
                    context_items,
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
                            context_items,
                            context_injection_records,
                        );
                    }
                };
            let payload_text = payload_artifacts.stdin_json.clone();
            let payload_cleanup_warnings = Arc::clone(&payload_artifacts.cleanup_warnings);
            if let Err(error) = runtime::preflight_bash_cwd_scope(
                &hook.command,
                self.bash_absolute_paths,
                self.bash_shell_expansion,
            ) {
                if let Some(outcome) = self.handle_hook_failure(HookFailureInput {
                    phase,
                    call,
                    hook,
                    hook_index: index,
                    started_record: &started_record,
                    activity: &activity,
                    diagnostics: &mut diagnostics,
                    lifecycle_records: &mut lifecycle_records,
                    context_items: &mut context_items,
                    context_injection_records: &mut context_injection_records,
                    category: HookFailureCategory::Runner,
                    detail: format!("hook command rejected: {error}"),
                    elapsed_ms: None,
                }) {
                    return outcome;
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
                    if let Some(outcome) = self.handle_hook_failure(HookFailureInput {
                        phase,
                        call,
                        hook,
                        hook_index: index,
                        started_record: &started_record,
                        activity: &activity,
                        diagnostics: &mut diagnostics,
                        lifecycle_records: &mut lifecycle_records,
                        context_items: &mut context_items,
                        context_injection_records: &mut context_injection_records,
                        category: run.category(),
                        detail: run.sanitized_summary(),
                        elapsed_ms: Some(run_started.elapsed().as_millis()),
                    }) {
                        return outcome;
                    }
                }
                Err(error) => {
                    if let Some(outcome) = self.handle_hook_failure(HookFailureInput {
                        phase,
                        call,
                        hook,
                        hook_index: index,
                        started_record: &started_record,
                        activity: &activity,
                        diagnostics: &mut diagnostics,
                        lifecycle_records: &mut lifecycle_records,
                        context_items: &mut context_items,
                        context_injection_records: &mut context_injection_records,
                        category: HookFailureCategory::Runner,
                        detail: format!("hook runner failed: {error}"),
                        elapsed_ms: Some(run_started.elapsed().as_millis()),
                    }) {
                        return outcome;
                    }
                }
            }
            drop(payload_artifacts);
            for warning in drain_payload_cleanup_warnings(&payload_cleanup_warnings) {
                diagnostics.push(HookDiagnostic {
                    phase,
                    tool_name: call.name.clone(),
                    label: hook.effective_label(),
                    category: HookFailureCategory::Runner,
                    policy: HookFailurePolicy::Warn,
                    target_ran: phase.is_after_event(),
                    message: warning,
                });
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

    fn handle_hook_failure(&self, input: HookFailureInput<'_>) -> Option<HookOutcome> {
        if input.phase.supports_context_injection()
            && input
                .hook
                .effective_provider_context_injection(&self.settings)
        {
            input
                .context_injection_records
                .push(hook_failed_context_injection_record(
                    input.phase,
                    input.call,
                    input.hook,
                    input.hook_index,
                    input
                        .hook
                        .effective_provider_context_max_bytes(&self.settings),
                ));
        }
        let diagnostic = self.diagnostic(
            input.phase,
            input.call,
            input.hook,
            input.category,
            input.phase.is_after_event(),
            input.detail,
        );
        input.lifecycle_records.push(
            input
                .started_record
                .clone()
                .failed(&diagnostic, input.elapsed_ms),
        );
        emit_hook_activity_failed(input.activity, input.phase, input.call, &diagnostic);
        match input
            .hook
            .failure_policy
            .unwrap_or(self.settings.failure_policy)
        {
            HookFailurePolicy::Ignore => None,
            HookFailurePolicy::Warn => {
                input.diagnostics.push(diagnostic);
                None
            }
            HookFailurePolicy::Block | HookFailurePolicy::Fail => Some(self.apply_policy(
                diagnostic,
                std::mem::take(input.diagnostics),
                std::mem::take(input.lifecycle_records),
                std::mem::take(input.context_items),
                std::mem::take(input.context_injection_records),
            )),
        }
    }

    fn apply_policy(
        &self,
        diagnostic: HookDiagnostic,
        mut diagnostics: Vec<HookDiagnostic>,
        lifecycle_records: Vec<HookLifecycleRecord>,
        context_items: Vec<ProviderConversationItem>,
        context_injection_records: Vec<HookContextInjectionRecord>,
    ) -> HookOutcome {
        match diagnostic.policy {
            HookFailurePolicy::Ignore => HookOutcome {
                action: HookAction::Continue,
                diagnostics,
                lifecycle_records,
                context_items,
                context_injection_records,
            },
            HookFailurePolicy::Warn => {
                diagnostics.push(diagnostic);
                HookOutcome {
                    action: HookAction::Continue,
                    diagnostics,
                    lifecycle_records,
                    context_items,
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
        let stdin_handle = thread::spawn(move || {
            let mut stdin = stdin;
            let result = stdin.write_all(&stdin_payload).and_then(|_| stdin.flush());
            let _ = stdin_tx.send(result.map_err(|error| error.to_string()));
        });

        let start = Instant::now();
        let mut timed_out = false;
        let mut stdin_done = false;
        let mut stdin_completion_observed = false;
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
                    Ok(Ok(())) => {
                        stdin_done = true;
                        stdin_completion_observed = true;
                    }
                    Ok(Err(error)) => {
                        stdin_completion_observed = true;
                        stdin_error = Some(error);
                    }
                    Err(mpsc::TryRecvError::Empty) => {}
                    Err(mpsc::TryRecvError::Disconnected) => {
                        stdin_completion_observed = true;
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
                    stdin_completion_observed = true;
                    false
                }
                Some(Err(error)) => {
                    stdin_completion_observed = true;
                    stdin_error = Some(error);
                    false
                }
                None => true,
            }
        } else {
            false
        };
        if stdin_join_timed_out && stdin_error.is_none() {
            // ponytail: Rust JoinHandle has no timeout; detached writer remains only when bounded completion wait timed out.
            stdin_error = Some("hook stdin writer still blocked after cleanup".to_string());
        }
        if stdin_completion_observed && stdin_handle.join().is_err() {
            stdin_error = Some("hook stdin writer panicked".to_string());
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
    cleanup_warnings: Arc<std::sync::Mutex<Vec<String>>>,
}

impl Drop for HookPayloadArtifacts {
    fn drop(&mut self) {
        for path in &self.cleanup_paths {
            if let Some(warning) = cleanup_payload_ref_path(path) {
                self.cleanup_warnings.lock().unwrap().push(warning);
            }
        }
    }
}

fn cleanup_payload_ref_path(path: &Path) -> Option<String> {
    let mut warnings = Vec::new();
    if let Err(error) = fs::remove_file(path) {
        warnings.push(format!("remove payload file: {error}"));
    }
    if let Some(parent) = path.parent()
        && let Err(error) = fs::remove_dir(parent)
    {
        warnings.push(format!("remove payload directory: {error}"));
    }
    (!warnings.is_empty()).then(|| {
        redact_sensitive_text(&format!(
            "hook payload ref cleanup incomplete: {}",
            warnings.join("; ")
        ))
    })
}

fn drain_payload_cleanup_warnings(warnings: &Arc<std::sync::Mutex<Vec<String>>>) -> Vec<String> {
    std::mem::take(&mut *warnings.lock().unwrap())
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
        let cleanup_warnings = Arc::new(std::sync::Mutex::new(Vec::new()));
        let request = request_payload(payload_mode, call);
        let result_payload = result.map(|result| result_payload(payload_mode, result));
        let body = payload_body(&request, result_payload.as_ref());
        let mut body_text = (payload_mode == HookPayloadMode::Full)
            .then(|| serde_json::to_string(&body))
            .transpose()?;
        let affected_paths = affected_paths_for_call(&self.cwd, call, self.path_policies);
        let context_envelope = context_envelope(&self.cwd, context);
        let should_try_ref_first = body_text
            .as_ref()
            .is_some_and(|text| text.len() > HOOK_MAX_STDIN_BYTES);
        if !should_try_ref_first {
            let envelope = envelope_value(EnvelopeValueInput {
                phase,
                hook,
                hook_index,
                call,
                context: &context_envelope,
                affected_paths: &affected_paths,
                payload_mode,
                failure_policy: hook.failure_policy.unwrap_or(self.settings.failure_policy),
                payload: json!({"inline": true, "status": "inline", "data": body.clone()}),
                payload_ref: Value::Null,
                request: request.clone(),
                result: result_payload.clone(),
            });
            let inline = serde_json::to_string(&envelope)?;
            if inline.len() <= HOOK_MAX_STDIN_BYTES {
                return Ok(HookPayloadArtifacts {
                    stdin_json: inline,
                    cleanup_paths: Vec::new(),
                    cleanup_warnings,
                });
            }
        }

        let body_text = match body_text.take() {
            Some(body_text) => body_text,
            None => serde_json::to_string(&body)?,
        };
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
                    cleanup_warnings,
                });
            }
            if let Some(warning) = cleanup_payload_ref_path(&path) {
                cleanup_warnings.lock().unwrap().push(warning);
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
            cleanup_warnings,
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
    let session_id = metadata
        .session_id
        .as_deref()
        .filter(|session_id| valid_payload_ref_session_id(session_id))
        .unwrap_or("no-session");
    Some(session_dir.join("hook-payloads").join(session_id))
}

fn valid_payload_ref_session_id(session_id: &str) -> bool {
    if session_id.is_empty()
        || session_id == "."
        || session_id == ".."
        || session_id.contains(['/', '\\', '.'])
        || session_id
            .chars()
            .any(|ch| ch.is_whitespace() || ch.is_control())
    {
        return false;
    }
    uuid::Uuid::parse_str(session_id).is_ok()
        || session_id
            .chars()
            .all(|ch| ch.is_ascii_hexdigit() || ch == '-')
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
    let raw_paths = affected_path_raw_values(call);
    raw_paths
        .into_iter()
        .filter_map(|raw_path| {
            normalize_affected_path(cwd, raw_path, source.resolution).map(|path| AffectedPath {
                path,
                kind: source.kind,
                source: source.source,
            })
        })
        .take(MAX_AFFECTED_PATHS)
        .collect()
}

fn affected_path_raw_values(call: &ToolCall) -> Vec<&str> {
    if call.name == "read"
        && let Some(paths) = call.arguments.get("paths").and_then(Value::as_array)
    {
        return paths.iter().filter_map(Value::as_str).collect();
    }
    call.arguments
        .get("path")
        .and_then(Value::as_str)
        .into_iter()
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
            source: "request.paths",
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
#[path = "tests.rs"]
mod tests;
