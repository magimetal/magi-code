use crate::{
    providers::ToolCall,
    tool_display::format_tool_block,
    tools::{
        ToolCapability, ToolResult,
        contract::{arg_key, metadata_key as meta, summary_metadata_label as summary_label},
    },
};
use regex::Regex;
use serde_json::Value;
use std::{
    io::Write,
    path::{Path, PathBuf},
    sync::OnceLock,
};

pub(crate) fn redact_sensitive_text(text: &str) -> String {
    let out = secret_token_regex().replace_all(text, "<redacted>");
    let out = bearer_regex().replace_all(&out, "${prefix}<redacted>");
    assignment_regex()
        .replace_all(&out, "${key}${sep}<redacted>")
        .into_owned()
}

#[derive(Debug, Default, Clone)]
pub(crate) struct StreamingRedactor {
    pending: String,
}

impl StreamingRedactor {
    const HOLD_BACK_CHARS: usize = 96;

    pub(crate) fn push(&mut self, text: &str) -> String {
        self.pending.push_str(text);
        let char_count = self.pending.chars().count();
        if char_count <= Self::HOLD_BACK_CHARS {
            return String::new();
        }
        let emit_chars = char_count - Self::HOLD_BACK_CHARS;
        let split = self
            .pending
            .char_indices()
            .nth(emit_chars)
            .map(|(index, _)| index)
            .unwrap_or(self.pending.len());
        let candidate = &self.pending[..split];
        let safe_split = candidate
            .rfind(|ch: char| ch.is_whitespace() || matches!(ch, ',' | ';' | '}' | ']'))
            .map(|index| index + self.pending[index..].chars().next().unwrap().len_utf8())
            .unwrap_or(0);
        if safe_split == 0 {
            return String::new();
        }
        let emitted = self.pending.drain(..safe_split).collect::<String>();
        redact_sensitive_text(&emitted)
    }

    pub(crate) fn flush(&mut self) -> String {
        if self.pending.is_empty() {
            return String::new();
        }
        redact_sensitive_text(&std::mem::take(&mut self.pending))
    }
}

pub(crate) fn is_credential_like_key(key: &str) -> bool {
    let normalized = key.to_ascii_lowercase().replace('-', "_");
    matches!(
        normalized.as_str(),
        "authorization"
            | "api_key"
            | "apikey"
            | "password"
            | "passwd"
            | "secret"
            | "token"
            | "access_token"
            | "accesstoken"
            | "refresh_token"
            | "refreshtoken"
            | "auth_token"
            | "authtoken"
            | "id_token"
            | "idtoken"
            | "client_secret"
            | "clientsecret"
            | "account_id"
            | "accountid"
            | "code"
            | "chatgpt_account_id"
    ) || normalized.ends_with("_api_key")
        || normalized.ends_with("_secret")
}

fn secret_token_regex() -> &'static Regex {
    static REGEX: OnceLock<Regex> = OnceLock::new();
    REGEX.get_or_init(|| Regex::new(r"\b(?:sk-[A-Za-z0-9_.-]+|eyJ[A-Za-z0-9_.-]+)\b").unwrap())
}

fn bearer_regex() -> &'static Regex {
    static REGEX: OnceLock<Regex> = OnceLock::new();
    REGEX.get_or_init(|| Regex::new(r"(?i)(?P<prefix>\bbearer\s+)[A-Za-z0-9._~+/=-]{8,}").unwrap())
}

fn assignment_regex() -> &'static Regex {
    static REGEX: OnceLock<Regex> = OnceLock::new();
    REGEX.get_or_init(|| {
        Regex::new(
            r#"(?ix)
            (?P<key>["']?\b(?:authorization|exa[_-]?api[_-]?key|api[_-]?key|key|password|passwd|secret|token|access[_-]?token|refresh[_-]?token|auth[_-]?token|id[_-]?token|client[_-]?secret|account[_-]?id|accountId|chatgpt-account-id|code)\b["']?)
            (?P<sep>\s*[:=]\s*)
            (?P<value>"[^"]*"|'[^']*'|[^\s,;}]+)
            "#,
        )
        .unwrap()
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ContextUsageSource {
    FallbackEstimate,
    TokenizerEstimate,
    FallbackProjection,
    TokenizerProjection,
    ProviderExact,
    ProviderPartial,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum OutputEvent {
    SessionHeader {
        session_id: Option<String>,
        model: String,
        cwd: PathBuf,
    },
    UserPrompt {
        text: String,
    },
    BashCommand {
        command: String,
    },
    ContextUsage {
        current_tokens: usize,
        max_tokens: usize,
        reasoning_tokens: Option<usize>,
        source: ContextUsageSource,
        request_sequence: u64,
    },
    ThinkingSummaryDelta {
        text: String,
    },
    ThinkingSummaryComplete {
        text: String,
    },
    AssistantDelta {
        text: String,
    },
    /// Complete assistant text for display-only reconciliation when best-effort
    /// deltas were dropped by a bounded TUI channel. Classic renderers ignore it
    /// so streamed CLI output is not duplicated.
    AssistantComplete {
        text: String,
    },
    ToolStarted {
        call: Box<ToolCall>,
        label: String,
    },
    Diagnostic {
        level: String,
        message: String,
    },
    HookDiagnostic {
        diagnostic: Box<crate::hooks::HookDiagnostic>,
    },
    ToolResult {
        call: Box<ToolCall>,
        result: Box<ToolResult>,
        summary: Box<ToolDisplaySummary>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ToolDisplaySummary {
    pub tool_name: String,
    pub status: ToolStatus,
    pub unicode_mark: &'static str,
    pub ascii_mark: &'static str,
    pub label: String,
    pub metadata: Vec<(String, String)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ToolStatus {
    Running,
    Writing,
    Success,
    Failure,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct ActivityId(pub(crate) String);

impl ActivityId {
    pub(crate) fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ActivityKind {
    Tool,
    Hook,
    SubagentBatch,
    SubagentTask,
    Assistant,
    Diagnostic,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ActivityStatus {
    Queued,
    Running,
    Writing,
    Success,
    Failed,
    // Retained for TUI activity rendering/state tests; cancellation currently reports via errors.
    #[allow(dead_code)]
    Canceled,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ActivityMetadata {
    pub(crate) label: String,
    pub(crate) detail: Option<String>,
    pub(crate) fields: Vec<(String, String)>,
}

impl ActivityMetadata {
    pub(crate) fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            detail: None,
            fields: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ActivityEvent {
    Started {
        id: ActivityId,
        parent_id: Option<ActivityId>,
        kind: ActivityKind,
        status: ActivityStatus,
        metadata: ActivityMetadata,
    },
    Delta {
        id: ActivityId,
        preview: String,
    },
    UsageUpdate {
        id: ActivityId,
        current_tokens: usize,
        max_tokens: usize,
        reasoning_tokens: Option<usize>,
        source: ContextUsageSource,
        request_sequence: u64,
    },
    FinalPreview {
        id: ActivityId,
        preview: String,
        metadata: Option<ActivityMetadata>,
        status: Option<ActivityStatus>,
    },
    Finished {
        id: ActivityId,
        status: ActivityStatus,
        metadata: Option<ActivityMetadata>,
    },
}

pub(crate) type ActivitySender = std::sync::Arc<dyn Fn(ActivityEvent) + Send + Sync>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum InvocationMode {
    Print,
    Shell,
    MissionControl,
    Subagent,
}

impl InvocationMode {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Print => "print",
            Self::Shell => "shell",
            Self::MissionControl => "mission_control",
            Self::Subagent => "subagent",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct HookContextMetadata {
    pub(crate) session_id: Option<String>,
    pub(crate) session_path: Option<PathBuf>,
    pub(crate) provider_id: Option<String>,
    pub(crate) model_id: Option<String>,
    pub(crate) agent_id: Option<String>,
    pub(crate) invocation_mode: InvocationMode,
    pub(crate) turn_id: Option<String>,
    pub(crate) message_id: Option<String>,
    pub(crate) subagent: bool,
}

impl HookContextMetadata {
    pub(crate) fn new(invocation_mode: InvocationMode) -> Self {
        Self {
            session_id: None,
            session_path: None,
            provider_id: None,
            model_id: None,
            agent_id: None,
            invocation_mode,
            turn_id: None,
            message_id: None,
            subagent: matches!(invocation_mode, InvocationMode::Subagent),
        }
    }

    pub(crate) fn for_tool_call(
        &self,
        turn_id: impl Into<String>,
        message_id: impl Into<String>,
    ) -> Self {
        let mut cloned = self.clone();
        cloned.turn_id = Some(turn_id.into());
        cloned.message_id = Some(message_id.into());
        cloned
    }
}

use crate::agent::cancellation::AgentCancellation;

#[derive(Clone)]
pub(crate) struct ToolDispatchContext {
    pub(crate) parent_activity_id: Option<ActivityId>,
    pub(crate) activity_sender: Option<ActivitySender>,
    pub(crate) hook_context: HookContextMetadata,
    pub(crate) cancellation: AgentCancellation,
}

impl ToolDispatchContext {
    pub(crate) fn new(
        parent_activity_id: Option<ActivityId>,
        activity_sender: Option<ActivitySender>,
    ) -> Self {
        Self::new_with_hook_context(
            parent_activity_id,
            activity_sender,
            HookContextMetadata::new(InvocationMode::Print),
        )
    }

    pub(crate) fn new_with_hook_context(
        parent_activity_id: Option<ActivityId>,
        activity_sender: Option<ActivitySender>,
        hook_context: HookContextMetadata,
    ) -> Self {
        Self::new_with_hook_context_and_cancellation(
            parent_activity_id,
            activity_sender,
            hook_context,
            AgentCancellation::default(),
        )
    }

    pub(crate) fn new_with_hook_context_and_cancellation(
        parent_activity_id: Option<ActivityId>,
        activity_sender: Option<ActivitySender>,
        hook_context: HookContextMetadata,
        cancellation: AgentCancellation,
    ) -> Self {
        Self {
            parent_activity_id,
            activity_sender,
            hook_context,
            cancellation,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum OutputMode {
    Plain,
    Rich(RichStyle),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct RichStyle {
    pub color: bool,
    pub unicode: bool,
}

pub(crate) fn output_mode(is_tty: bool, no_color: bool) -> OutputMode {
    if is_tty {
        OutputMode::Rich(RichStyle {
            color: !no_color,
            unicode: !no_color,
        })
    } else {
        OutputMode::Plain
    }
}

fn unicode_mark(status: ToolStatus) -> &'static str {
    match status {
        ToolStatus::Running | ToolStatus::Writing => "⟳",
        ToolStatus::Success => "✓",
        ToolStatus::Failure => "✗",
    }
}

fn ascii_mark(status: ToolStatus) -> &'static str {
    match status {
        ToolStatus::Running => "RUNNING",
        ToolStatus::Writing => "WRITING",
        ToolStatus::Success => "OK",
        ToolStatus::Failure => "FAIL",
    }
}

const ASSISTANT_FLUSH_BYTE_THRESHOLD: usize = 1024;

pub(crate) trait OutputRenderer {
    fn render(&mut self, event: &OutputEvent) -> anyhow::Result<()>;
    fn finish(&mut self) -> anyhow::Result<()>;
}

pub(crate) struct PlainOutputRenderer<'a, W: Write> {
    writer: &'a mut W,
    wrote_stream: bool,
    at_line_start: bool,
    active_thinking_text: String,
    active_thinking_redactor: StreamingRedactor,
    active_thinking_open: bool,
    assistant_redactor: StreamingRedactor,
    assistant_unflushed_bytes: usize,
}

impl<'a, W: Write> PlainOutputRenderer<'a, W> {
    pub(crate) fn new(writer: &'a mut W) -> Self {
        Self {
            writer,
            wrote_stream: false,
            at_line_start: true,
            active_thinking_text: String::new(),
            active_thinking_redactor: StreamingRedactor::default(),
            active_thinking_open: false,
            assistant_redactor: StreamingRedactor::default(),
            assistant_unflushed_bytes: 0,
        }
    }

    fn write_assistant_visible(&mut self, text: &str) -> anyhow::Result<()> {
        if text.is_empty() {
            return Ok(());
        }
        self.writer.write_all(text.as_bytes())?;
        self.wrote_stream = true;
        self.at_line_start = text.ends_with('\n');
        Ok(())
    }

    fn flush_assistant(&mut self) -> anyhow::Result<()> {
        let text = self.assistant_redactor.flush();
        self.write_assistant_visible(&text)?;
        if self.assistant_unflushed_bytes > 0 || !text.is_empty() {
            self.writer.flush()?;
            self.assistant_unflushed_bytes = 0;
        }
        Ok(())
    }

    fn flush_assistant_if_needed(&mut self, text: &str) -> anyhow::Result<()> {
        self.assistant_unflushed_bytes = self.assistant_unflushed_bytes.saturating_add(text.len());
        if text.contains('\n') || self.assistant_unflushed_bytes >= ASSISTANT_FLUSH_BYTE_THRESHOLD {
            self.flush_assistant()?;
        }
        Ok(())
    }

    fn write_thinking_visible(&mut self, text: &str) -> anyhow::Result<()> {
        if text.is_empty() {
            return Ok(());
        }
        self.writer.write_all(text.as_bytes())?;
        self.active_thinking_text.push_str(text);
        self.wrote_stream = true;
        self.at_line_start = text.ends_with('\n');
        Ok(())
    }

    fn flush_active_thinking_redactor(&mut self) -> anyhow::Result<()> {
        let text = self.active_thinking_redactor.flush();
        self.write_thinking_visible(&text)
    }

    fn render_thinking_delta(&mut self, text: &str) -> anyhow::Result<()> {
        self.flush_assistant()?;
        if !self.active_thinking_open {
            if !self.at_line_start {
                writeln!(self.writer)?;
            }
            writeln!(self.writer, "--- THINKING SUMMARY ---")?;
            self.active_thinking_open = true;
            self.at_line_start = true;
        }
        let emitted = self.active_thinking_redactor.push(text);
        self.write_thinking_visible(&emitted)?;
        if text.contains('\n') {
            self.flush_active_thinking_redactor()?;
        }
        self.writer.flush()?;
        Ok(())
    }

    fn render_thinking_complete(&mut self, text: &str) -> anyhow::Result<()> {
        self.flush_active_thinking_redactor()?;
        let text = redact_sensitive_text(text);
        if !self.active_thinking_open {
            return self.render_tool_block(&format!(
                "--- THINKING SUMMARY ---\n{text}\n--- END THINKING SUMMARY ---\n"
            ));
        }
        let suffix = text
            .strip_prefix(&self.active_thinking_text)
            .unwrap_or_default();
        if !suffix.is_empty() {
            self.writer.write_all(suffix.as_bytes())?;
        }
        if !self.at_line_start || !suffix.ends_with('\n') {
            writeln!(self.writer)?;
        }
        writeln!(self.writer, "--- END THINKING SUMMARY ---")?;
        self.writer.flush()?;
        self.active_thinking_text.clear();
        self.active_thinking_open = false;
        self.wrote_stream = true;
        self.at_line_start = true;
        Ok(())
    }

    fn flush_thinking(&mut self) -> anyhow::Result<()> {
        if self.active_thinking_open {
            self.flush_active_thinking_redactor()?;
            if !self.at_line_start {
                writeln!(self.writer)?;
            }
            writeln!(self.writer, "--- END THINKING SUMMARY ---")?;
            self.writer.flush()?;
            self.active_thinking_text.clear();
            self.active_thinking_open = false;
            self.at_line_start = true;
        }
        Ok(())
    }

    pub(crate) fn render_tool_block(&mut self, block: &str) -> anyhow::Result<()> {
        self.flush_thinking()?;
        self.flush_assistant()?;
        if !self.at_line_start {
            writeln!(self.writer)?;
        }
        self.writer.write_all(block.as_bytes())?;
        if !block.ends_with('\n') {
            writeln!(self.writer)?;
        }
        self.writer.flush()?;
        self.wrote_stream = true;
        self.at_line_start = true;
        Ok(())
    }
}

impl<W: Write> OutputRenderer for PlainOutputRenderer<'_, W> {
    fn render(&mut self, event: &OutputEvent) -> anyhow::Result<()> {
        match event {
            OutputEvent::SessionHeader { .. }
            | OutputEvent::UserPrompt { .. }
            | OutputEvent::BashCommand { .. }
            | OutputEvent::ContextUsage { .. }
            | OutputEvent::AssistantComplete { .. } => Ok(()),
            OutputEvent::ThinkingSummaryDelta { text } => self.render_thinking_delta(text),
            OutputEvent::ThinkingSummaryComplete { text } => self.render_thinking_complete(text),
            OutputEvent::ToolStarted { call, .. } => {
                if let Some(summary) = pending_tool_display_summary(call) {
                    let block = format_pending_tool_block(&summary);
                    self.render_tool_block(&block)?;
                }
                Ok(())
            }
            OutputEvent::AssistantDelta { text } => {
                self.flush_thinking()?;
                let emitted = self.assistant_redactor.push(text);
                self.write_assistant_visible(&emitted)?;
                self.flush_assistant_if_needed(text)?;
                Ok(())
            }
            OutputEvent::Diagnostic { level, message } => self.render_tool_block(&format!(
                "--- {} ---\n{}\n--- END ---\n",
                level.to_ascii_uppercase(),
                redact_sensitive_text(message)
            )),
            OutputEvent::HookDiagnostic { diagnostic } => self.render_tool_block(&format!(
                "--- HOOK WARNING: {} ---\n{}\n--- HOOK END ---\n",
                diagnostic.tool_name,
                diagnostic.sanitized_message()
            )),
            OutputEvent::ToolResult { call, result, .. } => {
                let block = format_tool_block(call, result);
                self.render_tool_block(&block)
            }
        }
    }

    fn finish(&mut self) -> anyhow::Result<()> {
        self.flush_thinking()?;
        self.flush_assistant()?;
        if self.wrote_stream && !self.at_line_start {
            writeln!(self.writer)?;
            self.at_line_start = true;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RichSection {
    User,
    Assistant,
    Thinking,
    Tool,
}

pub(crate) struct RichTranscriptRenderer<'a, W: Write> {
    writer: &'a mut W,
    style: RichStyle,
    header_rendered: bool,
    current_section: Option<RichSection>,
    at_line_start: bool,
    assistant_indent_pending: bool,
    thinking_indent_pending: bool,
    active_thinking_text: String,
    active_thinking_redactor: StreamingRedactor,
    active_thinking_open: bool,
    assistant_redactor: StreamingRedactor,
    assistant_unflushed_bytes: usize,
}

impl<'a, W: Write> RichTranscriptRenderer<'a, W> {
    pub(crate) fn new(writer: &'a mut W, style: RichStyle) -> Self {
        Self {
            writer,
            style,
            header_rendered: false,
            current_section: None,
            at_line_start: true,
            assistant_indent_pending: false,
            thinking_indent_pending: false,
            active_thinking_text: String::new(),
            active_thinking_redactor: StreamingRedactor::default(),
            active_thinking_open: false,
            assistant_redactor: StreamingRedactor::default(),
            assistant_unflushed_bytes: 0,
        }
    }

    fn write_assistant_visible(&mut self, text: &str) -> anyhow::Result<()> {
        for ch in text.chars() {
            if self.assistant_indent_pending {
                write!(self.writer, "  ")?;
                self.assistant_indent_pending = false;
                self.at_line_start = false;
            }
            write!(self.writer, "{ch}")?;
            if ch == '\n' {
                self.at_line_start = true;
                self.assistant_indent_pending = true;
            } else {
                self.at_line_start = false;
            }
        }
        Ok(())
    }

    fn flush_assistant(&mut self) -> anyhow::Result<()> {
        let text = self.assistant_redactor.flush();
        self.write_assistant_visible(&text)?;
        if self.assistant_unflushed_bytes > 0 || !text.is_empty() {
            self.writer.flush()?;
            self.assistant_unflushed_bytes = 0;
        }
        Ok(())
    }

    fn note_assistant_delta_for_flush(&mut self, text: &str) -> anyhow::Result<()> {
        self.assistant_unflushed_bytes = self.assistant_unflushed_bytes.saturating_add(text.len());
        if text.contains('\n') || self.assistant_unflushed_bytes >= ASSISTANT_FLUSH_BYTE_THRESHOLD {
            self.flush_assistant()?;
        }
        Ok(())
    }

    fn write_thinking_visible(&mut self, text: &str) -> anyhow::Result<()> {
        for ch in text.chars() {
            if self.thinking_indent_pending {
                write!(self.writer, "  ")?;
                self.thinking_indent_pending = false;
                self.at_line_start = false;
            }
            write!(self.writer, "{ch}")?;
            if ch == '\n' {
                self.at_line_start = true;
                self.thinking_indent_pending = true;
            } else {
                self.at_line_start = false;
            }
        }
        self.active_thinking_text.push_str(text);
        Ok(())
    }

    fn flush_active_thinking_redactor(&mut self) -> anyhow::Result<()> {
        let text = self.active_thinking_redactor.flush();
        self.write_thinking_visible(&text)
    }

    fn render_header(
        &mut self,
        session_id: Option<&str>,
        model: &str,
        cwd: &Path,
    ) -> anyhow::Result<()> {
        if self.header_rendered {
            return Ok(());
        }
        writeln!(
            self.writer,
            "magi-code · session {} · model {} · cwd {}",
            session_id.unwrap_or("<disabled>"),
            model,
            cwd.display()
        )?;
        self.header_rendered = true;
        self.at_line_start = true;
        Ok(())
    }

    fn begin_section(&mut self, section: RichSection, title: &str) -> anyhow::Result<()> {
        if section != RichSection::Thinking {
            self.flush_thinking()?;
        }
        self.flush_assistant()?;
        if !self.at_line_start {
            writeln!(self.writer)?;
        }
        if self.current_section.is_some() || self.header_rendered {
            writeln!(self.writer)?;
        }
        writeln!(self.writer, "{}", self.title(title))?;
        self.current_section = Some(section);
        self.at_line_start = true;
        self.assistant_indent_pending = matches!(section, RichSection::Assistant);
        self.thinking_indent_pending = matches!(section, RichSection::Thinking);
        Ok(())
    }

    fn title(&self, text: &str) -> String {
        if self.style.color {
            format!("\x1b[1m{text}\x1b[0m")
        } else {
            text.to_string()
        }
    }

    fn status_mark(&self, summary: &ToolDisplaySummary) -> &'static str {
        if self.style.unicode {
            summary.unicode_mark
        } else {
            summary.ascii_mark
        }
    }

    fn status_colored(&self, summary: &ToolDisplaySummary) -> String {
        let mark = self.status_mark(summary);
        if !self.style.color {
            return mark.to_string();
        }
        match summary.status {
            ToolStatus::Running | ToolStatus::Writing => format!("\x1b[33m{mark}\x1b[0m"),
            ToolStatus::Success => format!("\x1b[32m{mark}\x1b[0m"),
            ToolStatus::Failure => format!("\x1b[31m{mark}\x1b[0m"),
        }
    }

    fn render_indented_block(&mut self, text: &str) -> anyhow::Result<()> {
        for line in text.lines() {
            writeln!(self.writer, "  {line}")?;
        }
        self.at_line_start = true;
        Ok(())
    }

    fn render_assistant_delta(&mut self, text: &str) -> anyhow::Result<()> {
        self.flush_thinking()?;
        if self.current_section != Some(RichSection::Assistant) {
            self.begin_section(RichSection::Assistant, "Assistant")?;
        }
        let emitted = self.assistant_redactor.push(text);
        self.write_assistant_visible(&emitted)?;
        self.note_assistant_delta_for_flush(text)?;
        Ok(())
    }

    fn render_thinking_delta(&mut self, text: &str) -> anyhow::Result<()> {
        if !self.active_thinking_open {
            self.begin_section(RichSection::Thinking, "Thinking summary")?;
            self.active_thinking_open = true;
        }
        let emitted = self.active_thinking_redactor.push(text);
        self.write_thinking_visible(&emitted)?;
        if text.contains('\n') {
            self.flush_active_thinking_redactor()?;
        }
        self.writer.flush()?;
        Ok(())
    }

    fn render_thinking_complete(&mut self, text: &str) -> anyhow::Result<()> {
        self.flush_active_thinking_redactor()?;
        let text = redact_sensitive_text(text);
        if !self.active_thinking_open {
            self.begin_section(RichSection::Thinking, "Thinking summary")?;
            self.render_indented_block(&text)?;
            self.writer.flush()?;
            return Ok(());
        }
        let suffix = text
            .strip_prefix(&self.active_thinking_text)
            .unwrap_or_default();
        if !suffix.is_empty() {
            self.render_thinking_delta(suffix)?;
        }
        self.active_thinking_text.clear();
        self.active_thinking_open = false;
        self.thinking_indent_pending = false;
        self.writer.flush()?;
        Ok(())
    }

    fn flush_thinking(&mut self) -> anyhow::Result<()> {
        if self.active_thinking_open {
            self.flush_active_thinking_redactor()?;
            if !self.at_line_start {
                writeln!(self.writer)?;
                self.at_line_start = true;
            }
            self.active_thinking_text.clear();
            self.active_thinking_open = false;
            self.thinking_indent_pending = false;
        }
        Ok(())
    }

    fn render_tool(&mut self, summary: &ToolDisplaySummary) -> anyhow::Result<()> {
        self.flush_thinking()?;
        self.flush_assistant()?;
        let title = format!("Tool · {}", redact_sensitive_text(&summary.tool_name));
        self.begin_section(RichSection::Tool, &title)?;
        writeln!(
            self.writer,
            "  {} {}",
            self.status_colored(summary),
            summary.label
        )?;
        if !summary.metadata.is_empty() {
            let metadata = summary
                .metadata
                .iter()
                .map(|(key, value)| format!("{} {}", display_metadata_key(key), value))
                .collect::<Vec<_>>()
                .join(" · ");
            writeln!(self.writer, "    {metadata}")?;
        }
        self.writer.flush()?;
        self.at_line_start = true;
        Ok(())
    }
}

impl<W: Write> OutputRenderer for RichTranscriptRenderer<'_, W> {
    fn render(&mut self, event: &OutputEvent) -> anyhow::Result<()> {
        match event {
            OutputEvent::SessionHeader {
                session_id,
                model,
                cwd,
            } => self.render_header(session_id.as_deref(), model, cwd),
            OutputEvent::UserPrompt { text } => {
                self.begin_section(RichSection::User, "You")?;
                self.render_indented_block(&redact_sensitive_text(text))
            }
            OutputEvent::BashCommand { command } => {
                self.begin_section(RichSection::Tool, "Bash")?;
                self.render_indented_block(&format!("$ {}", redact_sensitive_text(command)))
            }
            OutputEvent::AssistantDelta { text } => self.render_assistant_delta(text),
            OutputEvent::ThinkingSummaryDelta { text } => self.render_thinking_delta(text),
            OutputEvent::ThinkingSummaryComplete { text } => self.render_thinking_complete(text),
            OutputEvent::AssistantComplete { .. } | OutputEvent::ContextUsage { .. } => Ok(()),
            OutputEvent::Diagnostic { level, message } => {
                self.flush_assistant()?;
                self.begin_section(RichSection::Tool, level)?;
                writeln!(self.writer, "  {}", redact_sensitive_text(message))?;
                self.writer.flush()?;
                Ok(())
            }
            OutputEvent::HookDiagnostic { diagnostic } => {
                self.flush_assistant()?;
                self.begin_section(RichSection::Tool, "Hook")?;
                writeln!(self.writer, "  {}", diagnostic.sanitized_message())?;
                self.writer.flush()?;
                Ok(())
            }
            OutputEvent::ToolStarted { call, .. } => {
                if let Some(summary) = pending_tool_display_summary(call) {
                    self.render_tool(&summary)?;
                }
                Ok(())
            }
            OutputEvent::ToolResult { summary, .. } => self.render_tool(summary),
        }
    }

    fn finish(&mut self) -> anyhow::Result<()> {
        self.flush_thinking()?;
        self.flush_assistant()?;
        if !self.at_line_start {
            writeln!(self.writer)?;
            self.at_line_start = true;
        }
        Ok(())
    }
}

pub(crate) enum CliRenderer<'a, W: Write> {
    Plain(PlainOutputRenderer<'a, W>),
    Rich(RichTranscriptRenderer<'a, W>),
}

impl<'a, W: Write> CliRenderer<'a, W> {
    pub(crate) fn new(writer: &'a mut W, mode: OutputMode) -> Self {
        match mode {
            OutputMode::Plain => Self::Plain(PlainOutputRenderer::new(writer)),
            OutputMode::Rich(style) => Self::Rich(RichTranscriptRenderer::new(writer, style)),
        }
    }

    pub(crate) fn render_tool_block(&mut self, block: &str) -> anyhow::Result<()> {
        match self {
            Self::Plain(renderer) => renderer.render_tool_block(block),
            Self::Rich(renderer) => {
                renderer.flush_thinking()?;
                renderer.flush_assistant()?;
                if !renderer.at_line_start {
                    writeln!(renderer.writer)?;
                }
                renderer.begin_section(RichSection::Tool, "Tool")?;
                for line in block.lines() {
                    writeln!(renderer.writer, "  {line}")?;
                }
                renderer.writer.flush()?;
                Ok(())
            }
        }
    }
}

impl<W: Write> OutputRenderer for CliRenderer<'_, W> {
    fn render(&mut self, event: &OutputEvent) -> anyhow::Result<()> {
        match self {
            Self::Plain(renderer) => renderer.render(event),
            Self::Rich(renderer) => renderer.render(event),
        }
    }

    fn finish(&mut self) -> anyhow::Result<()> {
        match self {
            Self::Plain(renderer) => renderer.finish(),
            Self::Rich(renderer) => renderer.finish(),
        }
    }
}

pub(crate) fn pending_tool_display_summary(call: &ToolCall) -> Option<ToolDisplaySummary> {
    let should_show_pending = match ToolCapability::from_dispatch_name(&call.name) {
        Some(
            ToolCapability::Write
            | ToolCapability::Edit
            | ToolCapability::Fffind
            | ToolCapability::WebSearch
            | ToolCapability::CodeSearch
            | ToolCapability::Browser,
        ) => true,
        Some(ToolCapability::Skill) => string_arg(&call.arguments, arg_key::REFERENCE).is_some(),
        _ => false,
    };
    if !should_show_pending {
        return None;
    }
    let status = pending_tool_status(call);
    let metadata = pending_tool_metadata(call)
        .into_iter()
        .map(|(key, value)| (key, redact_sensitive_text(&value)))
        .collect();
    Some(ToolDisplaySummary {
        tool_name: call.name.clone(),
        status,
        unicode_mark: unicode_mark(status),
        ascii_mark: ascii_mark(status),
        label: tool_display_label(call),
        metadata,
    })
}

pub(crate) fn format_pending_tool_block(summary: &ToolDisplaySummary) -> String {
    let mut lines = Vec::new();
    lines.push(format!("STATUS: {}", tool_status_label(summary.status)));
    lines.push(format!("LABEL: {}", summary.label));
    for (key, value) in &summary.metadata {
        lines.push(format!("{}: {}", key.to_ascii_uppercase(), value));
    }
    let mut block = lines.join("\n");
    block.push('\n');
    block
}

pub(crate) fn tool_status_label(status: ToolStatus) -> &'static str {
    match status {
        ToolStatus::Running => "running",
        ToolStatus::Writing => "writing",
        ToolStatus::Success => "success",
        ToolStatus::Failure => "failure",
    }
}

pub(crate) fn pending_activity_status(call: &ToolCall) -> ActivityStatus {
    match pending_tool_status(call) {
        ToolStatus::Writing => ActivityStatus::Writing,
        _ => ActivityStatus::Running,
    }
}

fn pending_tool_status(call: &ToolCall) -> ToolStatus {
    if matches!(
        ToolCapability::from_dispatch_name(&call.name),
        Some(ToolCapability::Write)
    ) {
        ToolStatus::Writing
    } else {
        ToolStatus::Running
    }
}

pub(crate) fn tool_display_summary(call: &ToolCall, result: &ToolResult) -> ToolDisplaySummary {
    let tool_name = if result.tool_name.is_empty() {
        call.name.clone()
    } else {
        result.tool_name.clone()
    };
    let status = if result.success {
        ToolStatus::Success
    } else {
        ToolStatus::Failure
    };
    let label = tool_display_label(call);
    let metadata = tool_metadata(call, result)
        .into_iter()
        .map(|(key, value)| (key, redact_sensitive_text(&value)))
        .collect();
    ToolDisplaySummary {
        tool_name,
        status,
        unicode_mark: unicode_mark(status),
        ascii_mark: ascii_mark(status),
        label,
        metadata,
    }
}

pub(crate) fn tool_display_label(call: &ToolCall) -> String {
    redact_sensitive_text(&tool_label(call))
}

fn tool_label(call: &ToolCall) -> String {
    match ToolCapability::from_dispatch_name(&call.name) {
        Some(ToolCapability::Bash) => string_arg(&call.arguments, arg_key::COMMAND)
            .or_else(|| string_arg(&call.arguments, arg_key::CMD))
            .map(|command| format!("{} {command}", call.name))
            .unwrap_or_else(|| call.name.clone()),
        Some(ToolCapability::Browser) => string_arg(&call.arguments, arg_key::COMMAND)
            .map(|command| format!("browser {command}"))
            .unwrap_or_else(|| call.name.clone()),
        Some(ToolCapability::Edit | ToolCapability::Write) => {
            string_arg(&call.arguments, arg_key::PATH)
                .map(|path| format!("{} {path}", call.name))
                .unwrap_or_else(|| call.name.clone())
        }
        Some(ToolCapability::Read) => string_arg(&call.arguments, arg_key::PATH)
            .map(|path| format!("{} {path}", call.name))
            .or_else(|| {
                call.arguments
                    .get(arg_key::PATHS)
                    .and_then(Value::as_array)
                    .map(|paths| format!("{} {}", call.name, file_count_label(paths.len())))
            })
            .unwrap_or_else(|| call.name.clone()),
        Some(ToolCapability::Ffgrep) => string_arg(&call.arguments, arg_key::PATTERN)
            .map(|pattern| format!("{} {pattern}", call.name))
            .unwrap_or_else(|| call.name.clone()),
        Some(ToolCapability::Fffind) => string_arg(&call.arguments, arg_key::QUERY)
            .map(|query| format!("{} {query}", call.name))
            .unwrap_or_else(|| call.name.clone()),
        Some(ToolCapability::Skill) => string_arg(&call.arguments, arg_key::NAME)
            .map(|name| format!("{} {name}", call.name))
            .unwrap_or_else(|| call.name.clone()),
        Some(ToolCapability::ParallelSubagents) => call
            .arguments
            .get(arg_key::TASKS)
            .and_then(Value::as_array)
            .map(|tasks| format!("parallel_subagents · {}", task_count_label(tasks.len())))
            .unwrap_or_else(|| call.name.clone()),
        Some(ToolCapability::WebSearch | ToolCapability::CodeSearch) => {
            string_arg(&call.arguments, arg_key::QUERY)
                .or_else(|| {
                    call.arguments
                        .get(arg_key::QUERIES)
                        .and_then(Value::as_array)
                        .map(|queries| format!("{} queries", queries.len()))
                })
                .map(|query| format!("{} {query}", call.name))
                .unwrap_or_else(|| call.name.clone())
        }
        None => call.name.clone(),
    }
}

fn pending_tool_metadata(call: &ToolCall) -> Vec<(String, String)> {
    let mut metadata = Vec::new();
    match ToolCapability::from_dispatch_name(&call.name) {
        Some(ToolCapability::Write) => {
            if let Some(content) = call.arguments.get(arg_key::CONTENT).and_then(Value::as_str) {
                metadata.push((summary_label::BYTES.to_string(), content.len().to_string()));
            }
        }
        Some(ToolCapability::Edit) => {
            if let Some(count) = call
                .arguments
                .get(arg_key::EDITS)
                .and_then(Value::as_array)
                .map(Vec::len)
            {
                metadata.push((summary_label::EDIT_COUNT.to_string(), count.to_string()));
            }
        }
        Some(ToolCapability::Skill) => {
            if let Some(reference) = string_arg(&call.arguments, arg_key::REFERENCE) {
                metadata.push((summary_label::REFERENCE.to_string(), reference));
            }
        }
        Some(ToolCapability::WebSearch) => {
            if let Some(query_count) = call
                .arguments
                .get(arg_key::QUERIES)
                .and_then(Value::as_array)
                .map(|queries| queries.len())
            {
                metadata.push((meta::QUERY_COUNT.to_string(), query_count.to_string()));
            } else {
                metadata.push((meta::QUERY_COUNT.to_string(), "1".to_string()));
            }
        }
        Some(ToolCapability::CodeSearch) => {}
        Some(ToolCapability::Browser) => {
            if let Some(mode) = string_arg(&call.arguments, arg_key::MODE) {
                metadata.push((meta::MODE.to_string(), mode));
            }
        }
        Some(ToolCapability::Fffind) => {
            if let Some(path) = string_arg(&call.arguments, arg_key::PATH) {
                metadata.push((summary_label::PATH.to_string(), path));
            }
            if let Some(limit) = scalar_value(call.arguments.get(arg_key::LIMIT)) {
                metadata.push((summary_label::LIMIT.to_string(), limit));
            }
        }
        _ => {}
    }
    metadata
}

fn tool_metadata(call: &ToolCall, result: &ToolResult) -> Vec<(String, String)> {
    let mut metadata = Vec::new();
    match ToolCapability::from_dispatch_name(&call.name) {
        Some(ToolCapability::Bash) => {
            push_arg_or_meta(
                &mut metadata,
                summary_label::TIMEOUT,
                &call.arguments,
                &result.metadata,
                arg_key::TIMEOUT,
            );
            push_meta(
                &mut metadata,
                summary_label::EXIT_CODE,
                &result.metadata,
                meta::EXIT_CODE,
            );
            push_meta(
                &mut metadata,
                summary_label::TIMED_OUT,
                &result.metadata,
                meta::TIMED_OUT,
            );
            metadata.push((
                summary_label::OUTPUT_LINES.to_string(),
                line_count(&result.content).to_string(),
            ));
        }
        Some(ToolCapability::Edit) => {
            if let Some(count) = call
                .arguments
                .get(arg_key::EDITS)
                .and_then(Value::as_array)
                .map(Vec::len)
            {
                metadata.push((summary_label::EDIT_COUNT.to_string(), count.to_string()));
            } else {
                push_meta(
                    &mut metadata,
                    summary_label::EDIT_COUNT,
                    &result.metadata,
                    meta::EDITS,
                );
            }
        }
        Some(ToolCapability::Write) => {
            push_meta(
                &mut metadata,
                summary_label::BYTES,
                &result.metadata,
                meta::BYTES,
            );
        }
        Some(ToolCapability::Read) => {
            if let Some(count) = call
                .arguments
                .get(arg_key::PATHS)
                .and_then(Value::as_array)
                .map(Vec::len)
            {
                metadata.push((summary_label::FILES.to_string(), count.to_string()));
            }
            push_arg_or_meta(
                &mut metadata,
                summary_label::OFFSET,
                &call.arguments,
                &result.metadata,
                meta::OFFSET,
            );
            push_arg_or_meta(
                &mut metadata,
                summary_label::LIMIT,
                &call.arguments,
                &result.metadata,
                meta::LIMIT,
            );
            metadata.push((
                summary_label::OUTPUT_LINES.to_string(),
                line_count(&result.content).to_string(),
            ));
        }
        Some(ToolCapability::Ffgrep) => {
            push_arg_or_meta(
                &mut metadata,
                summary_label::PATH,
                &call.arguments,
                &result.metadata,
                meta::PATH,
            );
            push_arg_or_meta(
                &mut metadata,
                summary_label::LIMIT,
                &call.arguments,
                &result.metadata,
                meta::LIMIT,
            );
            push_meta(
                &mut metadata,
                summary_label::MATCHES_RETURNED,
                &result.metadata,
                meta::MATCHES_RETURNED,
            );
            push_meta(
                &mut metadata,
                summary_label::EXIT_CODE,
                &result.metadata,
                meta::EXIT_CODE,
            );
            metadata.push((
                summary_label::OUTPUT_LINES.to_string(),
                line_count(&result.content).to_string(),
            ));
        }
        Some(ToolCapability::Fffind) => {
            push_arg_or_meta(
                &mut metadata,
                summary_label::PATH,
                &call.arguments,
                &result.metadata,
                meta::PATH,
            );
            push_arg_or_meta(
                &mut metadata,
                summary_label::LIMIT,
                &call.arguments,
                &result.metadata,
                meta::LIMIT,
            );
            push_meta(
                &mut metadata,
                summary_label::MATCHES_RETURNED,
                &result.metadata,
                meta::MATCHES_RETURNED,
            );
            metadata.push((
                summary_label::OUTPUT_LINES.to_string(),
                line_count(&result.content).to_string(),
            ));
        }
        Some(ToolCapability::ParallelSubagents) => {
            if let Some(tasks) = call.arguments.get(arg_key::TASKS).and_then(Value::as_array) {
                metadata.push((summary_label::TASKS.to_string(), tasks.len().to_string()));
                if let Some(identities) = subagent_identity_metadata(tasks) {
                    metadata.push((summary_label::IDENTITIES.to_string(), identities));
                }
            }
            if let Some(summary) = result.metadata.get(meta::SUMMARY) {
                if let Some(value) = scalar_value(summary.get(meta::TOTAL_TOKENS)) {
                    metadata.push((summary_label::TOTAL_TOKENS.to_string(), value));
                }
                for key in [meta::TOTAL, meta::COMPLETED, meta::FAILED] {
                    if let Some(value) = scalar_value(summary.get(key)) {
                        metadata.push((key.to_string(), value));
                    }
                }
            }
        }
        Some(ToolCapability::Skill) => {
            push_arg_or_meta(
                &mut metadata,
                summary_label::REFERENCE,
                &call.arguments,
                &result.metadata,
                meta::REFERENCE,
            );
        }
        Some(ToolCapability::WebSearch) => {
            push_meta(
                &mut metadata,
                meta::QUERY_COUNT,
                &result.metadata,
                meta::QUERY_COUNT,
            );
            push_meta(
                &mut metadata,
                meta::RESULTS,
                &result.metadata,
                meta::TOTAL_RESULTS,
            );
            push_meta(
                &mut metadata,
                meta::TRUNCATED,
                &result.metadata,
                meta::TRUNCATED,
            );
            push_meta(
                &mut metadata,
                meta::TIMEOUT,
                &result.metadata,
                meta::TIMEOUT,
            );
        }
        Some(ToolCapability::CodeSearch) => {
            push_meta(
                &mut metadata,
                meta::RESULTS,
                &result.metadata,
                meta::RESULTS,
            );
            push_meta(
                &mut metadata,
                meta::TRUNCATED,
                &result.metadata,
                meta::TRUNCATED,
            );
            push_meta(
                &mut metadata,
                meta::TIMEOUT,
                &result.metadata,
                meta::TIMEOUT,
            );
        }
        Some(ToolCapability::Browser) => {
            push_meta(&mut metadata, meta::ACTION, &result.metadata, meta::ACTION);
            push_meta(&mut metadata, meta::MODE, &result.metadata, meta::MODE);
            push_meta(
                &mut metadata,
                summary_label::EXIT_CODE,
                &result.metadata,
                meta::EXIT_CODE,
            );
            push_meta(
                &mut metadata,
                summary_label::TIMED_OUT,
                &result.metadata,
                meta::TIMED_OUT,
            );
            push_meta(
                &mut metadata,
                meta::TRUNCATED,
                &result.metadata,
                meta::TRUNCATED,
            );
        }
        None => {}
    }
    metadata
}

fn display_metadata_key(key: &str) -> String {
    match key {
        summary_label::EXIT_CODE => "exit".to_string(),
        summary_label::OUTPUT_LINES => "lines".to_string(),
        summary_label::EDIT_COUNT => "edits".to_string(),
        summary_label::TIMED_OUT => "timed_out".to_string(),
        summary_label::MATCHES_RETURNED => "matches".to_string(),
        summary_label::IDENTITIES => "identities".to_string(),
        summary_label::TOTAL_TOKENS => "tokens".to_string(),
        other => other.replace('_', " "),
    }
}

fn subagent_identity_metadata(tasks: &[Value]) -> Option<String> {
    let identities = tasks
        .iter()
        .enumerate()
        .filter_map(|(index, task)| {
            task.get(arg_key::IDENTITY)
                .and_then(Value::as_str)
                .map(|identity| format!("g{}={identity}", index + 1))
        })
        .collect::<Vec<_>>();
    (!identities.is_empty()).then(|| identities.join(", "))
}

fn string_arg(args: &Value, key: &str) -> Option<String> {
    args.get(key).and_then(Value::as_str).map(str::to_string)
}

fn task_count_label(count: usize) -> String {
    let unit = if count == 1 { "task" } else { "tasks" };
    format!("{count} {unit}")
}

fn file_count_label(count: usize) -> String {
    let unit = if count == 1 { "file" } else { "files" };
    format!("{count} {unit}")
}

fn push_arg_or_meta(
    metadata: &mut Vec<(String, String)>,
    label: &str,
    args: &Value,
    meta: &Value,
    key: &str,
) {
    if let Some(value) = scalar_value(args.get(key)) {
        metadata.push((label.to_string(), value));
    } else {
        push_meta(metadata, label, meta, key);
    }
}

fn push_meta(metadata: &mut Vec<(String, String)>, label: &str, meta: &Value, key: &str) {
    if let Some(value) = scalar_value(meta.get(key)) {
        metadata.push((label.to_string(), value));
    }
}

fn scalar_value(value: Option<&Value>) -> Option<String> {
    match value? {
        Value::String(text) => Some(text.clone()),
        Value::Bool(value) => Some(value.to_string()),
        Value::Number(value) => Some(value.to_string()),
        _ => None,
    }
}

fn line_count(content: &str) -> usize {
    content.lines().count()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn call(name: &str, arguments: Value) -> ToolCall {
        ToolCall {
            id: "call_1".to_string(),
            name: name.to_string(),
            arguments,
        }
    }

    fn result(name: &str, success: bool, content: &str, metadata: Value) -> ToolResult {
        ToolResult {
            tool_name: name.to_string(),
            success,
            content: content.to_string(),
            metadata,
            display: crate::tools::ToolResultDisplay::default(),
        }
    }

    struct CountingWriter {
        bytes: Vec<u8>,
        flushes: usize,
    }

    impl CountingWriter {
        fn new() -> Self {
            Self {
                bytes: Vec::new(),
                flushes: 0,
            }
        }

        fn text(&self) -> String {
            String::from_utf8(self.bytes.clone()).unwrap()
        }
    }

    impl Write for CountingWriter {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.bytes.extend_from_slice(buf);
            Ok(buf.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            self.flushes += 1;
            Ok(())
        }
    }

    #[test]
    fn plain_renderer_coalesces_assistant_delta_flushes_and_preserves_order() {
        let call = call("read", json!({"path":"file.txt"}));
        let result = result("read", true, "ok", json!({}));
        let summary = tool_display_summary(&call, &result);
        let mut output = CountingWriter::new();
        {
            let mut renderer = PlainOutputRenderer::new(&mut output);

            renderer
                .render(&OutputEvent::AssistantDelta {
                    text: "a".to_string(),
                })
                .unwrap();
            renderer
                .render(&OutputEvent::AssistantDelta {
                    text: "b".to_string(),
                })
                .unwrap();
            assert_eq!(renderer.writer.flushes, 0);
            renderer
                .render(&OutputEvent::ToolResult {
                    call: Box::new(call),
                    result: Box::new(result),
                    summary: Box::new(summary),
                })
                .unwrap();
            renderer
                .render(&OutputEvent::AssistantDelta {
                    text: "c".to_string(),
                })
                .unwrap();
            renderer.finish().unwrap();
        }

        let text = output.text();
        assert!(text.contains("ab\nSTATUS: success"));
        assert!(text.contains("OUTPUT:\nok\nc\n"));
        assert!(output.flushes < 4);
    }

    #[test]
    fn rich_renderer_coalesces_assistant_delta_flushes_until_finish() {
        let mut output = CountingWriter::new();
        {
            let mut renderer = RichTranscriptRenderer::new(
                &mut output,
                RichStyle {
                    color: false,
                    unicode: false,
                },
            );

            renderer
                .render(&OutputEvent::AssistantDelta {
                    text: "hello".to_string(),
                })
                .unwrap();
            renderer
                .render(&OutputEvent::AssistantDelta {
                    text: " world".to_string(),
                })
                .unwrap();
            assert_eq!(renderer.writer.flushes, 0);
            renderer.finish().unwrap();
        }

        assert!(output.text().contains("Assistant\n  hello world\n"));
        assert_eq!(output.flushes, 1);
    }

    #[test]
    fn plain_renderer_redacts_split_assistant_secret_across_deltas() {
        let assistant_secret = "sentinelAssistantToken123";
        let thinking_secret = "sentinelThinkingToken123";
        let mut output = Vec::new();
        let mut renderer = PlainOutputRenderer::new(&mut output);

        renderer
            .render(&OutputEvent::AssistantDelta {
                text: "assistant api_".to_string(),
            })
            .unwrap();
        renderer
            .render(&OutputEvent::AssistantDelta {
                text: "key=".to_string(),
            })
            .unwrap();
        renderer
            .render(&OutputEvent::AssistantDelta {
                text: format!("{assistant_secret}\n"),
            })
            .unwrap();
        renderer
            .render(&OutputEvent::ThinkingSummaryDelta {
                text: "thinking Bear".to_string(),
            })
            .unwrap();
        renderer
            .render(&OutputEvent::ThinkingSummaryDelta {
                text: "er ".to_string(),
            })
            .unwrap();
        renderer
            .render(&OutputEvent::ThinkingSummaryDelta {
                text: format!("{thinking_secret}\n"),
            })
            .unwrap();
        renderer
            .render(&OutputEvent::ThinkingSummaryComplete {
                text: format!("thinking Bearer {thinking_secret}\n"),
            })
            .unwrap();
        renderer.finish().unwrap();

        let text = String::from_utf8(output).unwrap();
        assert!(text.contains("api_key=<redacted>"), "{text}");
        assert!(text.contains("Bearer <redacted>"), "{text}");
        assert!(!text.contains(assistant_secret), "{text}");
        assert!(!text.contains(thinking_secret), "{text}");
    }

    #[test]
    fn rich_renderer_redacts_assistant_and_user_prompt_secrets() {
        let user_secret = "sentinelUserSecret123";
        let assistant_secret = "sentinelAssistantBearer123";
        let thinking_secret = "sentinelRichThinking123";
        let mut output = Vec::new();
        let mut renderer = RichTranscriptRenderer::new(
            &mut output,
            RichStyle {
                color: false,
                unicode: false,
            },
        );

        renderer
            .render(&OutputEvent::UserPrompt {
                text: format!("please use api_key={user_secret}"),
            })
            .unwrap();
        renderer
            .render(&OutputEvent::AssistantDelta {
                text: "assistant Bear".to_string(),
            })
            .unwrap();
        renderer
            .render(&OutputEvent::AssistantDelta {
                text: "er ".to_string(),
            })
            .unwrap();
        renderer
            .render(&OutputEvent::AssistantDelta {
                text: format!("{assistant_secret}\n"),
            })
            .unwrap();
        renderer
            .render(&OutputEvent::ThinkingSummaryDelta {
                text: "api_".to_string(),
            })
            .unwrap();
        renderer
            .render(&OutputEvent::ThinkingSummaryDelta {
                text: format!("key={thinking_secret}\n"),
            })
            .unwrap();
        renderer.finish().unwrap();

        let text = String::from_utf8(output).unwrap();
        assert!(text.contains("api_key=<redacted>"), "{text}");
        assert!(text.contains("Bearer <redacted>"), "{text}");
        assert!(!text.contains(user_secret), "{text}");
        assert!(!text.contains(assistant_secret), "{text}");
        assert!(!text.contains(thinking_secret), "{text}");
    }

    #[test]
    fn output_mode_uses_rich_only_for_tty() {
        assert_eq!(output_mode(false, false), OutputMode::Plain);
        assert_eq!(output_mode(false, true), OutputMode::Plain);
        assert_eq!(
            output_mode(true, false),
            OutputMode::Rich(RichStyle {
                color: true,
                unicode: true,
            })
        );
        assert_eq!(
            output_mode(true, true),
            OutputMode::Rich(RichStyle {
                color: false,
                unicode: false,
            })
        );
    }

    #[test]
    fn rich_renderer_outputs_transcript_sections_without_duplicate_assistant() {
        let call = call("bash", json!({"command":"cargo test parser"}));
        let result = result("bash", false, "error\n", json!({"exit_code":101}));
        let summary = tool_display_summary(&call, &result);
        let mut output = Vec::new();
        let mut renderer = RichTranscriptRenderer::new(
            &mut output,
            RichStyle {
                color: false,
                unicode: false,
            },
        );

        renderer
            .render(&OutputEvent::SessionHeader {
                session_id: Some("abc123".to_string()),
                model: "gpt-test".to_string(),
                cwd: PathBuf::from("/repo"),
            })
            .unwrap();
        renderer
            .render(&OutputEvent::UserPrompt {
                text: "Fix test".to_string(),
            })
            .unwrap();
        renderer
            .render(&OutputEvent::AssistantDelta {
                text: "I'll check".to_string(),
            })
            .unwrap();
        renderer
            .render(&OutputEvent::AssistantDelta {
                text: " it.\nDone".to_string(),
            })
            .unwrap();
        renderer
            .render(&OutputEvent::AssistantComplete {
                text: "I'll check it.\nDone".to_string(),
            })
            .unwrap();
        renderer
            .render(&OutputEvent::ToolResult {
                call: Box::new(call),
                result: Box::new(result),
                summary: Box::new(summary),
            })
            .unwrap();
        renderer.finish().unwrap();

        let text = String::from_utf8(output).unwrap();
        assert!(text.contains("magi-code · session abc123 · model gpt-test · cwd /repo\n\nYou\n"));
        assert!(text.contains(
            "You\n  Fix test\n\nAssistant\n  I'll check it.\n  Done\n\nTool · bash\n  FAIL bash cargo test parser\n    exit 101 · lines 1\n"
        ));
        assert_eq!(text.matches("Assistant").count(), 1);
        assert_eq!(text.matches("I'll check it.").count(), 1);
        assert!(!text.contains("\x1b["));
    }

    #[test]
    fn rich_renderer_can_emit_color_and_unicode_for_tty_policy() {
        let call = call("read", json!({"path":"src/main.rs"}));
        let result = result("read", true, "hello", json!({}));
        let summary = tool_display_summary(&call, &result);
        let mut output = Vec::new();
        let mut renderer = RichTranscriptRenderer::new(
            &mut output,
            RichStyle {
                color: true,
                unicode: true,
            },
        );
        renderer
            .render(&OutputEvent::SessionHeader {
                session_id: None,
                model: "gpt-test".to_string(),
                cwd: PathBuf::from("/repo"),
            })
            .unwrap();
        renderer
            .render(&OutputEvent::AssistantDelta {
                text: "hello".to_string(),
            })
            .unwrap();
        renderer
            .render(&OutputEvent::ToolResult {
                call: Box::new(call),
                result: Box::new(result),
                summary: Box::new(summary),
            })
            .unwrap();
        renderer.finish().unwrap();
        let text = String::from_utf8(output).unwrap();
        assert!(text.contains("\x1b[1mAssistant\x1b[0m"));
        assert!(text.contains("\x1b[1mTool · read\x1b[0m"));
        assert!(text.contains("\x1b[32m✓\x1b[0m read src/main.rs"));
        assert!(!text.contains("OK read src/main.rs"));
    }

    #[test]
    fn rich_renderer_no_color_uses_ascii_status_marks() {
        let call = call("read", json!({"path":"src/main.rs"}));
        let result = result("read", true, "hello", json!({}));
        let summary = tool_display_summary(&call, &result);
        let mut output = Vec::new();
        let mut renderer = RichTranscriptRenderer::new(
            &mut output,
            RichStyle {
                color: false,
                unicode: false,
            },
        );

        renderer
            .render(&OutputEvent::ToolResult {
                call: Box::new(call),
                result: Box::new(result),
                summary: Box::new(summary),
            })
            .unwrap();
        renderer.finish().unwrap();

        let text = String::from_utf8(output).unwrap();
        assert!(text.contains("Tool · read\n  OK read src/main.rs\n"));
        assert!(!text.contains('✓'));
        assert!(!text.contains("\x1b["));
    }

    #[test]
    fn bash_summary_is_deterministic() {
        let summary = tool_display_summary(
            &call(
                "bash",
                json!({"command":"cargo test parser", "timeout": 10}),
            ),
            &result(
                "bash",
                false,
                "one\ntwo\n",
                json!({"exit_code":101,"timed_out":false}),
            ),
        );

        assert_eq!(summary.tool_name, "bash");
        assert_eq!(summary.status, ToolStatus::Failure);
        assert_eq!(summary.unicode_mark, "✗");
        assert_eq!(summary.ascii_mark, "FAIL");
        assert_eq!(summary.label, "bash cargo test parser");
        assert_eq!(
            summary.metadata,
            vec![
                ("timeout".to_string(), "10".to_string()),
                ("exit_code".to_string(), "101".to_string()),
                ("timed_out".to_string(), "false".to_string()),
                ("output_lines".to_string(), "2".to_string()),
            ]
        );
    }

    #[test]
    fn edit_summary_uses_path_and_edit_count_without_payloads() {
        let summary = tool_display_summary(
            &call(
                "edit",
                json!({"path":"src/lib.rs","edits":[{"oldText":"secret","newText":"other"}]}),
            ),
            &result("edit", true, "applied", json!({})),
        );

        assert_eq!(summary.status, ToolStatus::Success);
        assert_eq!(summary.unicode_mark, "✓");
        assert_eq!(summary.ascii_mark, "OK");
        assert_eq!(summary.label, "edit src/lib.rs");
        assert_eq!(
            summary.metadata,
            vec![("edit_count".to_string(), "1".to_string())]
        );
    }

    #[test]
    fn read_summary_uses_path_and_range_metadata() {
        let summary = tool_display_summary(
            &call("read", json!({"path":"src/main.rs","offset":2,"limit":4})),
            &result("read", true, "a\nb\nc", json!({})),
        );

        assert_eq!(summary.label, "read src/main.rs");
        assert_eq!(
            summary.metadata,
            vec![
                ("offset".to_string(), "2".to_string()),
                ("limit".to_string(), "4".to_string()),
                ("output_lines".to_string(), "3".to_string()),
            ]
        );
    }

    #[test]
    fn read_summary_uses_file_count_for_multi_file_args() {
        let summary = tool_display_summary(
            &call("read", json!({"paths":["a.txt", "b.txt"]})),
            &result(
                "read",
                true,
                "--- FILE: a.txt ---\na\n\n--- FILE: b.txt ---\nb",
                json!({}),
            ),
        );

        assert_eq!(summary.label, "read 2 files");
        assert_eq!(
            summary.metadata,
            vec![
                ("files".to_string(), "2".to_string()),
                ("output_lines".to_string(), "5".to_string()),
            ]
        );
    }

    #[test]
    fn write_and_ffgrep_summaries_use_safe_metadata() {
        let write = tool_display_summary(
            &call("write", json!({"path":"src/lib.rs","content":"secret"})),
            &result("write", true, "wrote", json!({"bytes":6})),
        );
        assert_eq!(write.label, "write src/lib.rs");
        assert_eq!(write.metadata, vec![("bytes".to_string(), "6".to_string())]);

        let grep = tool_display_summary(
            &call("ffgrep", json!({"pattern":"TODO","path":"src","limit":5})),
            &result(
                "ffgrep",
                true,
                "src/lib.rs:1:TODO\n",
                json!({"matches_returned":1}),
            ),
        );
        assert_eq!(grep.label, "ffgrep TODO");
        assert_eq!(
            grep.metadata,
            vec![
                ("path".to_string(), "src".to_string()),
                ("limit".to_string(), "5".to_string()),
                ("matches_returned".to_string(), "1".to_string()),
                ("output_lines".to_string(), "1".to_string()),
            ]
        );

        let find = tool_display_summary(
            &call(
                "fffind",
                json!({"query":"sk-testSecret123456","path":"src","limit":5}),
            ),
            &result(
                "fffind",
                true,
                "src/lib.rs\n",
                json!({"matches_returned":1}),
            ),
        );
        assert_eq!(find.label, "fffind <redacted>");
        assert_eq!(
            find.metadata,
            vec![
                ("path".to_string(), "src".to_string()),
                ("limit".to_string(), "5".to_string()),
                ("matches_returned".to_string(), "1".to_string()),
                ("output_lines".to_string(), "1".to_string()),
            ]
        );
    }

    #[test]
    fn skill_summary_uses_loaded_skill_name_in_label() {
        let summary = tool_display_summary(
            &call("skill", json!({"name":"rust-dev"})),
            &result("skill", true, "# Rust Dev", json!({"kind":"skill"})),
        );

        assert_eq!(summary.label, "skill rust-dev");
        assert!(summary.metadata.is_empty());
    }

    #[test]
    fn skill_reference_summary_includes_reference_metadata() {
        let summary = tool_display_summary(
            &call(
                "skill",
                json!({"name":"rust-dev","reference":"references/checklist.md"}),
            ),
            &result(
                "skill",
                true,
                "# Checklist",
                json!({"kind":"reference","reference":"references/checklist.md"}),
            ),
        );

        assert_eq!(summary.label, "skill rust-dev");
        assert_eq!(
            summary.metadata,
            vec![(
                "reference".to_string(),
                "references/checklist.md".to_string()
            )]
        );
    }

    #[test]
    fn skill_reference_summary_falls_back_to_result_metadata() {
        let summary = tool_display_summary(
            &call("skill", json!({"name":"rust-dev"})),
            &result(
                "skill",
                true,
                "# Checklist",
                json!({"kind":"reference","reference":"references/checklist.md"}),
            ),
        );

        assert_eq!(summary.label, "skill rust-dev");
        assert_eq!(
            summary.metadata,
            vec![(
                "reference".to_string(),
                "references/checklist.md".to_string()
            )]
        );
    }

    #[test]
    fn rich_renderer_outputs_skill_reference_metadata() {
        let call = call(
            "skill",
            json!({"name":"rust-dev","reference":"references/checklist.md"}),
        );
        let result = result(
            "skill",
            true,
            "# Checklist",
            json!({"kind":"reference","reference":"references/checklist.md"}),
        );
        let summary = tool_display_summary(&call, &result);
        let mut output = Vec::new();
        let mut renderer = RichTranscriptRenderer::new(
            &mut output,
            RichStyle {
                color: false,
                unicode: false,
            },
        );

        renderer
            .render(&OutputEvent::ToolResult {
                call: Box::new(call),
                result: Box::new(result),
                summary: Box::new(summary),
            })
            .unwrap();
        renderer.finish().unwrap();

        let text = String::from_utf8(output).unwrap();
        assert!(text.contains("Tool · skill"));
        assert!(text.contains("OK skill rust-dev"));
        assert!(text.contains("reference references/checklist.md"));
    }

    #[test]
    fn parallel_subagents_summary_uses_aggregate_safe_metadata() {
        let summary = tool_display_summary(
            &call(
                "parallel_subagents",
                json!({"tasks":[{"intent":"inspect"},{"intent":"test"}],"concurrency":4}),
            ),
            &result(
                "parallel_subagents",
                true,
                "{\"summary\":{}}",
                json!({"summary":{"total":2,"completed":2,"failed":0,"total_tokens":12345}}),
            ),
        );

        assert_eq!(summary.label, "parallel_subagents · 2 tasks");
        assert_eq!(
            summary.metadata,
            vec![
                ("tasks".to_string(), "2".to_string()),
                ("total_tokens".to_string(), "12345".to_string()),
                ("total".to_string(), "2".to_string()),
                ("completed".to_string(), "2".to_string()),
                ("failed".to_string(), "0".to_string()),
            ]
        );
    }

    #[test]
    fn parallel_subagents_summary_includes_selected_task_identities() {
        let summary = tool_display_summary(
            &call(
                "parallel_subagents",
                json!({"tasks":[{"intent":"inspect","identity":"frontend-dev"},{"intent":"test"}],"concurrency":2}),
            ),
            &result(
                "parallel_subagents",
                true,
                "{}",
                json!({"summary":{"total":2,"completed":2,"failed":0}}),
            ),
        );

        assert_eq!(summary.label, "parallel_subagents · 2 tasks");
        assert_eq!(
            summary.metadata,
            vec![
                ("tasks".to_string(), "2".to_string()),
                ("identities".to_string(), "g1=frontend-dev".to_string()),
                ("total".to_string(), "2".to_string()),
                ("completed".to_string(), "2".to_string()),
                ("failed".to_string(), "0".to_string()),
            ]
        );
    }

    #[test]
    fn parallel_subagents_summary_omits_identity_metadata_when_no_identity_selected() {
        let summary = tool_display_summary(
            &call(
                "parallel_subagents",
                json!({"tasks":[{"intent":"inspect"},{"intent":"test"}],"concurrency":2}),
            ),
            &result(
                "parallel_subagents",
                true,
                "{}",
                json!({"summary":{"total":2,"completed":2,"failed":0}}),
            ),
        );

        assert!(!summary.metadata.iter().any(|(key, _)| key == "identities"));
    }

    #[test]
    fn parallel_subagents_rendering_does_not_leak_child_secret_payloads() {
        let secret = "sk-childSecret123456";
        let summary = tool_display_summary(
            &call(
                "parallel_subagents",
                json!({"tasks":[{"intent":"inspect"}],"concurrency":1}),
            ),
            &result(
                "parallel_subagents",
                false,
                &format!(
                    r#"{{"results":[{{"id":"g1","output":"{secret}","error":"token={secret}"}}]}}"#
                ),
                json!({"summary":{"total":1,"completed":0,"failed":1}}),
            ),
        );
        assert_eq!(summary.label, "parallel_subagents · 1 task");
        assert_eq!(
            summary.metadata,
            vec![
                ("tasks".to_string(), "1".to_string()),
                ("total".to_string(), "1".to_string()),
                ("completed".to_string(), "0".to_string()),
                ("failed".to_string(), "1".to_string()),
            ]
        );
        assert!(!format!("{:?}", summary).contains(secret));
    }

    #[test]
    fn activity_renderer_redacts_secret_values() {
        let secret = "sk-testSecret123456";
        let summary = tool_display_summary(
            &call("bash", json!({"command": format!("echo {secret}")})),
            &result("bash", true, "ok", json!({})),
        );
        assert!(summary.label.contains("<redacted>"));
        assert!(!summary.label.contains(secret));
    }

    #[test]
    fn plain_renderer_outputs_thinking_summary_between_assistant_and_tool() {
        let mut output = Vec::new();
        let mut renderer = PlainOutputRenderer::new(&mut output);

        renderer
            .render(&OutputEvent::AssistantDelta {
                text: "answer".to_string(),
            })
            .unwrap();
        renderer
            .render(&OutputEvent::ThinkingSummaryComplete {
                text: "provider summary".to_string(),
            })
            .unwrap();

        let text = String::from_utf8(output).unwrap();
        assert!(
            text.contains("answer\n--- THINKING SUMMARY ---\nprovider summary"),
            "{text}"
        );
    }

    #[test]
    fn plain_renderer_streams_thinking_deltas_as_one_block() {
        let mut output = Vec::new();
        let mut renderer = PlainOutputRenderer::new(&mut output);

        renderer
            .render(&OutputEvent::ThinkingSummaryDelta {
                text: "think".to_string(),
            })
            .unwrap();
        renderer
            .render(&OutputEvent::ThinkingSummaryDelta {
                text: "ing".to_string(),
            })
            .unwrap();
        renderer
            .render(&OutputEvent::ThinkingSummaryComplete {
                text: "thinking".to_string(),
            })
            .unwrap();

        let text = String::from_utf8(output).unwrap();
        assert_eq!(
            text.matches("--- THINKING SUMMARY ---").count(),
            1,
            "{text}"
        );
        assert_eq!(
            text.matches("--- END THINKING SUMMARY ---").count(),
            1,
            "{text}"
        );
        assert!(
            text.contains("--- THINKING SUMMARY ---\nthinking\n--- END THINKING SUMMARY ---"),
            "{text}"
        );
    }

    #[test]
    fn rich_renderer_outputs_distinct_thinking_summary_section() {
        let mut output = Vec::new();
        let mut renderer = RichTranscriptRenderer::new(
            &mut output,
            RichStyle {
                color: false,
                unicode: false,
            },
        );

        renderer
            .render(&OutputEvent::ThinkingSummaryComplete {
                text: "provider summary".to_string(),
            })
            .unwrap();

        let text = String::from_utf8(output).unwrap();
        assert!(
            text.contains("Thinking summary\n  provider summary"),
            "{text}"
        );
    }

    #[test]
    fn redact_sensitive_text_handles_common_secret_shapes_without_counts() {
        let redacted = redact_sensitive_text(
            r#"Bearer abcdefghijk password = "open sesame" token=tokensecret {"accountId":"acct-secret-123","access_token":"plain-secret","api_key":"api-secret","input_tokens":42,"token_estimate":9,"status":"error"} cwd=/tmp/project id=call_123"#,
        );
        assert!(redacted.contains("Bearer <redacted>"));
        assert!(redacted.contains("password = <redacted>"));
        assert!(redacted.contains("token=<redacted>"));
        assert!(redacted.contains(r#""accountId":<redacted>"#));
        assert!(redacted.contains(r#""access_token":<redacted>"#));
        assert!(redacted.contains(r#""api_key":<redacted>"#));
        assert!(redacted.contains(r#""input_tokens":42"#));
        assert!(redacted.contains(r#""token_estimate":9"#));
        assert!(redacted.contains(r#""status":"error""#));
        assert!(redacted.contains("cwd=/tmp/project"));
        assert!(!redacted.contains("abcdefghijk"));
        assert!(!redacted.contains("open sesame"));
        assert!(!redacted.contains("tokensecret"));
        assert!(!redacted.contains("acct-secret-123"));
        assert!(!redacted.contains("plain-secret"));
        assert!(!redacted.contains("api-secret"));
    }

    #[test]
    fn redact_sensitive_text_redacts_bearer_tokens() {
        let redacted = redact_sensitive_text("server replied Bearer sentinelBearerToken123");

        assert_eq!(redacted, "server replied Bearer <redacted>");
        assert!(!redacted.contains("sentinelBearerToken123"));
    }

    #[test]
    fn redact_sensitive_text_redacts_api_key_assignments() {
        let redacted = redact_sensitive_text("api_key = sentinel-api-key");

        assert_eq!(redacted, "api_key = <redacted>");
        assert!(!redacted.contains("sentinel-api-key"));
    }

    #[test]
    fn redact_sensitive_text_redacts_exa_api_key_assignments() {
        let redacted = redact_sensitive_text(
            "EXA_API_KEY=sk-exaSecret123456 x-api-key: sk-headerSecret123456",
        );

        assert!(redacted.contains("EXA_API_KEY=<redacted>"));
        assert!(redacted.contains("x-api-key: <redacted>"));
        assert!(!redacted.contains("sk-exaSecret"));
        assert!(!redacted.contains("sk-headerSecret"));
    }

    #[test]
    fn redact_sensitive_text_redacts_oauth_token_keys() {
        let redacted = redact_sensitive_text(
            r#"access_token="sentinel-access" refresh_token='sentinel-refresh' id_token=sentinel-id"#,
        );

        assert!(redacted.contains("access_token=<redacted>"));
        assert!(redacted.contains("refresh_token=<redacted>"));
        assert!(redacted.contains("id_token=<redacted>"));
        assert!(!redacted.contains("sentinel-access"));
        assert!(!redacted.contains("sentinel-refresh"));
        assert!(!redacted.contains("sentinel-id"));
    }

    #[test]
    fn redact_sensitive_text_preserves_non_secret_text() {
        let text = "cwd=/tmp/project input_tokens=42 status=ok model=demo";

        assert_eq!(redact_sensitive_text(text), text);
    }

    #[test]
    fn credential_like_key_does_not_match_usage_counts() {
        assert!(!is_credential_like_key("input_tokens"));
        assert!(!is_credential_like_key("output_token_count"));
        assert!(!is_credential_like_key("token_estimate"));
        assert!(is_credential_like_key("access_token"));
        assert!(is_credential_like_key("api_key"));
        assert!(!is_credential_like_key("key"));
    }

    #[test]
    fn search_summaries_show_queries_results_and_pending_state() {
        let pending =
            pending_tool_display_summary(&call("web_search", json!({"queries":["rust", "cargo"]})))
                .unwrap();
        assert_eq!(pending.label, "web_search 2 queries");
        assert_eq!(
            pending.metadata,
            vec![("query_count".to_string(), "2".to_string())]
        );

        let web = tool_display_summary(
            &call("web_search", json!({"query":"rust"})),
            &result(
                "web_search",
                true,
                "ok",
                json!({"query_count":1,"total_results":2,"truncated":false,"timeout":false}),
            ),
        );
        assert_eq!(web.label, "web_search rust");
        assert_eq!(
            web.metadata,
            vec![
                ("query_count".to_string(), "1".to_string()),
                ("results".to_string(), "2".to_string()),
                ("truncated".to_string(), "false".to_string()),
                ("timeout".to_string(), "false".to_string()),
            ]
        );

        let code = tool_display_summary(
            &call("code_search", json!({"query":"reqwest timeout"})),
            &result(
                "code_search",
                true,
                "ok",
                json!({"results":3,"truncated":true}),
            ),
        );
        assert_eq!(code.label, "code_search reqwest timeout");
        assert_eq!(
            code.metadata,
            vec![
                ("results".to_string(), "3".to_string()),
                ("truncated".to_string(), "true".to_string()),
            ]
        );
    }

    #[test]
    fn unknown_summary_keeps_minimal_tool_identity() {
        let summary = tool_display_summary(
            &call("custom", json!({"path":"safe.txt","token":"secret"})),
            &result("custom", true, "ok", json!({"exit_code":0})),
        );

        assert_eq!(summary.tool_name, "custom");
        assert_eq!(summary.label, "custom");
        assert!(summary.metadata.is_empty());
    }

    #[test]
    fn pending_write_summary_uses_path_and_content_bytes_without_content() {
        let secret = "secret payload";
        let summary = pending_tool_display_summary(&call(
            "write",
            json!({"path":"src/lib.rs","content":secret}),
        ))
        .unwrap();

        assert_eq!(summary.status, ToolStatus::Writing);
        assert_eq!(summary.unicode_mark, "⟳");
        assert_eq!(summary.ascii_mark, "WRITING");
        assert_eq!(summary.label, "write src/lib.rs");
        assert_eq!(
            summary.metadata,
            vec![("bytes".to_string(), "14".to_string())]
        );
        assert!(!format!("{:?}", summary).contains(secret));
    }

    #[test]
    fn pending_edit_summary_uses_path_and_edit_count_without_payloads() {
        let summary = pending_tool_display_summary(&call(
            "edit",
            json!({"path":"src/lib.rs","edits":[{"oldText":"secret","newText":"other"}]}),
        ))
        .unwrap();

        assert_eq!(summary.status, ToolStatus::Running);
        assert_eq!(summary.label, "edit src/lib.rs");
        assert_eq!(
            summary.metadata,
            vec![("edit_count".to_string(), "1".to_string())]
        );
        let debug = format!("{:?}", summary);
        assert!(!debug.contains("oldText"));
        assert!(!debug.contains("newText"));
        assert!(!debug.contains("secret"));
    }

    #[test]
    fn skill_reference_pending_summary_includes_reference_metadata() {
        let summary = pending_tool_display_summary(&call(
            "skill",
            json!({"name":"rust-dev","reference":"references/checklist.md"}),
        ))
        .unwrap();

        assert_eq!(summary.status, ToolStatus::Running);
        assert_eq!(summary.label, "skill rust-dev");
        assert_eq!(
            summary.metadata,
            vec![(
                "reference".to_string(),
                "references/checklist.md".to_string()
            )]
        );
    }

    #[test]
    fn skill_load_pending_summary_is_omitted() {
        assert!(pending_tool_display_summary(&call("skill", json!({"name":"rust-dev"}))).is_none());
    }

    #[test]
    fn non_mutating_tool_has_no_pending_transcript_summary() {
        assert!(
            pending_tool_display_summary(&call("read", json!({"path":"src/lib.rs"}))).is_none()
        );
    }

    #[test]
    fn plain_renderer_outputs_pending_write_before_final_result() {
        let call = call(
            "write",
            json!({"path":"file.txt","content":"secret payload"}),
        );
        let result = result("write", true, "wrote", json!({"bytes":14}));
        let summary = tool_display_summary(&call, &result);
        let mut output = Vec::new();
        let mut renderer = PlainOutputRenderer::new(&mut output);

        renderer
            .render(&OutputEvent::ToolStarted {
                call: Box::new(call.clone()),
                label: tool_display_label(&call),
            })
            .unwrap();
        renderer
            .render(&OutputEvent::ToolResult {
                call: Box::new(call),
                result: Box::new(result),
                summary: Box::new(summary),
            })
            .unwrap();

        let text = String::from_utf8(output).unwrap();
        let running = text.find("STATUS: writing").unwrap();
        let success = text.find("STATUS: success").unwrap();
        assert!(running < success);
        assert!(text.contains("LABEL: write file.txt"));
        assert!(text.contains("BYTES: 14"));
        assert!(!text.contains("secret payload"));
    }

    #[test]
    fn plain_renderer_outputs_pending_edit_before_final_failure() {
        let call = call(
            "edit",
            json!({"path":"file.txt","edits":[{"oldText":"secret","newText":"other"}]}),
        );
        let result = result("edit", false, "missing text", json!({}));
        let summary = tool_display_summary(&call, &result);
        let mut output = Vec::new();
        let mut renderer = PlainOutputRenderer::new(&mut output);

        renderer
            .render(&OutputEvent::ToolStarted {
                call: Box::new(call.clone()),
                label: tool_display_label(&call),
            })
            .unwrap();
        renderer
            .render(&OutputEvent::ToolResult {
                call: Box::new(call),
                result: Box::new(result),
                summary: Box::new(summary),
            })
            .unwrap();

        let text = String::from_utf8(output).unwrap();
        assert!(text.find("STATUS: running").unwrap() < text.find("STATUS: failure").unwrap());
        assert!(text.contains("EDIT_COUNT: 1"));
        assert!(!text.contains("oldText"));
        assert!(!text.contains("newText"));
        assert!(!text.contains("secret"));
    }

    #[test]
    fn rich_renderer_outputs_pending_write_with_safe_metadata() {
        let call = call(
            "write",
            json!({"path":"file.txt","content":"secret payload"}),
        );
        let mut output = Vec::new();
        let mut renderer = RichTranscriptRenderer::new(
            &mut output,
            RichStyle {
                color: false,
                unicode: false,
            },
        );

        renderer
            .render(&OutputEvent::ToolStarted {
                call: Box::new(call),
                label: "write file.txt".to_string(),
            })
            .unwrap();

        let text = String::from_utf8(output).unwrap();
        assert!(text.contains("Tool · write\n  WRITING write file.txt\n    bytes 14\n"));
        assert!(!text.contains("secret payload"));
    }

    #[test]
    fn plain_renderer_outputs_pending_skill_reference_metadata() {
        let call = call(
            "skill",
            json!({"name":"rust-dev","reference":"references/checklist.md"}),
        );
        let mut output = Vec::new();
        let mut renderer = PlainOutputRenderer::new(&mut output);

        renderer
            .render(&OutputEvent::ToolStarted {
                call: Box::new(call),
                label: "skill rust-dev".to_string(),
            })
            .unwrap();

        let text = String::from_utf8(output).unwrap();
        assert!(!text.contains("TOOL START"));
        assert!(text.contains("STATUS: running"));
        assert!(text.contains("LABEL: skill rust-dev"));
        assert!(text.contains("REFERENCE: references/checklist.md"));
    }

    #[test]
    fn rich_renderer_outputs_pending_skill_reference_metadata() {
        let call = call(
            "skill",
            json!({"name":"rust-dev","reference":"references/checklist.md"}),
        );
        let mut output = Vec::new();
        let mut renderer = RichTranscriptRenderer::new(
            &mut output,
            RichStyle {
                color: false,
                unicode: false,
            },
        );

        renderer
            .render(&OutputEvent::ToolStarted {
                call: Box::new(call),
                label: "skill rust-dev".to_string(),
            })
            .unwrap();

        let text = String::from_utf8(output).unwrap();
        assert!(text.contains(
            "Tool · skill\n  RUNNING skill rust-dev\n    reference references/checklist.md\n"
        ));
    }

    #[test]
    fn pending_tool_start_after_assistant_delta_preserves_newline_hygiene() {
        let call = call("write", json!({"path":"file.txt","content":"hi"}));
        let mut output = Vec::new();
        let mut renderer = PlainOutputRenderer::new(&mut output);

        renderer
            .render(&OutputEvent::AssistantDelta {
                text: "before".to_string(),
            })
            .unwrap();
        renderer
            .render(&OutputEvent::ToolStarted {
                call: Box::new(call),
                label: "write file.txt".to_string(),
            })
            .unwrap();

        let text = String::from_utf8(output).unwrap();
        assert!(text.contains("before\nSTATUS: writing"));
    }

    #[test]
    fn plain_renderer_keeps_sequential_write_edit_lifecycle_order_readable() {
        let write_call = call("write", json!({"path":"a.txt","content":"alpha"}));
        let write_result = result("write", true, "wrote 5 bytes", json!({"bytes":5}));
        let edit_call = call(
            "edit",
            json!({"path":"a.txt","edits":[{"oldText":"alpha","newText":"beta"}]}),
        );
        let edit_result = result("edit", true, "applied 1 edit", json!({}));
        let mut output = Vec::new();
        let mut renderer = PlainOutputRenderer::new(&mut output);

        renderer
            .render(&OutputEvent::AssistantDelta {
                text: "before".to_string(),
            })
            .unwrap();
        renderer
            .render(&OutputEvent::ToolStarted {
                call: Box::new(write_call.clone()),
                label: tool_display_label(&write_call),
            })
            .unwrap();
        renderer
            .render(&OutputEvent::ToolResult {
                summary: Box::new(tool_display_summary(&write_call, &write_result)),
                call: Box::new(write_call),
                result: Box::new(write_result),
            })
            .unwrap();
        renderer
            .render(&OutputEvent::ToolStarted {
                call: Box::new(edit_call.clone()),
                label: tool_display_label(&edit_call),
            })
            .unwrap();
        renderer
            .render(&OutputEvent::ToolResult {
                summary: Box::new(tool_display_summary(&edit_call, &edit_result)),
                call: Box::new(edit_call),
                result: Box::new(edit_result),
            })
            .unwrap();
        renderer
            .render(&OutputEvent::AssistantDelta {
                text: "after".to_string(),
            })
            .unwrap();
        renderer.finish().unwrap();

        let text = String::from_utf8(output).unwrap();
        let before = text.find("before").unwrap();
        let write_running = text.find("LABEL: write a.txt").unwrap();
        let write_success = text.find("STATUS: success").unwrap();
        let edit_running = text.find("LABEL: edit a.txt").unwrap();
        let edit_success = text.rfind("STATUS: success").unwrap();
        let after = text.find("after").unwrap();
        assert!(before < write_running);
        assert!(write_running < write_success);
        assert!(write_success < edit_running);
        assert!(edit_running < edit_success);
        assert!(edit_success < after);
        assert!(!text.contains("alpha"));
        assert!(!text.contains("beta"));
    }

    #[test]
    fn browser_summary_and_pending_display_redact_connect_url() {
        let call = call(
            "browser",
            json!({"command":"snapshot -i","mode":"connect","connectUrl":"http://user:secret@localhost:9222?token=sk-liveSecret123456"}),
        );
        let pending = pending_tool_display_summary(&call).unwrap();
        assert_eq!(pending.label, "browser snapshot -i");
        assert_eq!(pending.status, ToolStatus::Running);
        assert!(
            pending
                .metadata
                .iter()
                .any(|(key, value)| key == "mode" && value == "connect")
        );

        let summary = tool_display_summary(
            &call,
            &result(
                "browser",
                false,
                "failed",
                json!({"action":"snapshot","mode":"connect","connect_url":"http://<redacted>@localhost:9222?<redacted>","exit_code":7,"timed_out":false,"truncated":false}),
            ),
        );
        assert_eq!(summary.label, "browser snapshot -i");
        assert!(
            summary
                .metadata
                .iter()
                .any(|(key, value)| key == "action" && value == "snapshot")
        );
        assert!(
            summary
                .metadata
                .iter()
                .any(|(key, value)| key == "exit_code" && value == "7")
        );
        assert!(!format!("{summary:?}").contains("sk-liveSecret"));
    }

    #[test]
    fn plain_renderer_preserves_current_visible_tool_block() {
        let call = call("read", json!({"path":"file.txt"}));
        let result = result("read", true, "hello", json!({}));
        let summary = tool_display_summary(&call, &result);
        let mut output = Vec::new();
        let mut renderer = PlainOutputRenderer::new(&mut output);

        renderer
            .render(&OutputEvent::ToolResult {
                call: Box::new(call),
                result: Box::new(result),
                summary: Box::new(summary),
            })
            .unwrap();
        renderer
            .render(&OutputEvent::AssistantDelta {
                text: "done".to_string(),
            })
            .unwrap();
        renderer.finish().unwrap();

        let text = String::from_utf8(output).unwrap();
        assert!(!text.contains("TOOL START"));
        assert!(text.contains("STATUS: success"));
        assert!(text.contains("PATH: file.txt"));
        assert!(text.contains("OUTPUT:\nhello"));
        assert!(text.contains("OUTPUT:\nhello\ndone\n"));
    }
}
