use crate::{
    ChatMessage, Usage,
    output::{ContextUsageSource, redact_sensitive_text},
    persistence::atomic_write,
    providers::{ProviderConversationItem, ProviderRequest, ProviderToolResult},
    sessions::{
        Session, SessionEvent, SessionEventKind, SessionReadDiagnostic,
        latest_valid_compaction_checkpoint,
    },
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ContextBudget {
    #[serde(default = "default_context_enabled")]
    pub enabled: bool,
    #[serde(default = "default_max_tokens")]
    pub max_tokens: usize,
    #[serde(default = "default_reserve_tokens")]
    pub reserve_tokens: usize,
    #[serde(default = "default_keep_recent_tokens")]
    pub keep_recent_tokens: usize,
}

impl Default for ContextBudget {
    fn default() -> Self {
        Self {
            enabled: true,
            max_tokens: default_max_tokens(),
            reserve_tokens: default_reserve_tokens(),
            keep_recent_tokens: default_keep_recent_tokens(),
        }
    }
}

fn default_context_enabled() -> bool {
    true
}
fn default_max_tokens() -> usize {
    128_000
}
fn default_reserve_tokens() -> usize {
    16_384
}
fn default_keep_recent_tokens() -> usize {
    20_000
}

impl ContextBudget {
    pub fn threshold_tokens(&self) -> usize {
        self.max_tokens.saturating_sub(self.reserve_tokens)
    }
}

pub fn estimate_text_tokens(text: &str) -> usize {
    text.chars().count().div_ceil(4).max(1)
}

pub fn estimate_messages_tokens(messages: &[ChatMessage]) -> usize {
    messages
        .iter()
        .map(|message| estimate_text_tokens(&message.content) + 4)
        .sum()
}

pub fn usage_input_tokens(usage: &Usage) -> usize {
    usize::try_from(usage.input).unwrap_or(usize::MAX)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ContextTokenCount {
    pub(crate) tokens: usize,
    pub(crate) source: ContextUsageSource,
}

pub(crate) fn estimate_provider_request_input_tokens(request: &ProviderRequest) -> usize {
    request
        .conversation_items()
        .iter()
        .map(fallback_estimate_conversation_item_tokens)
        .sum()
}

pub(crate) fn project_provider_request_input_tokens(
    provider_id: &str,
    request: &ProviderRequest,
) -> ContextTokenCount {
    let Some(bpe) = tokenizer_for_provider_model(provider_id, &request.model) else {
        return ContextTokenCount {
            tokens: estimate_provider_request_input_tokens(request),
            source: ContextUsageSource::FallbackEstimate,
        };
    };
    ContextTokenCount {
        tokens: request
            .conversation_items()
            .iter()
            .map(|item| tokenizer_count_conversation_item_tokens(bpe, item))
            .sum(),
        source: ContextUsageSource::TokenizerEstimate,
    }
}

pub(crate) fn project_text_tokens(provider_id: &str, model: &str, text: &str) -> ContextTokenCount {
    if let Some(bpe) = tokenizer_for_provider_model(provider_id, model) {
        return ContextTokenCount {
            tokens: bpe.encode_with_special_tokens(text).len().max(1),
            source: ContextUsageSource::TokenizerProjection,
        };
    }
    ContextTokenCount {
        tokens: estimate_text_tokens(text),
        source: ContextUsageSource::FallbackProjection,
    }
}

fn tokenizer_for_provider_model(
    provider_id: &str,
    model: &str,
) -> Option<&'static tiktoken_rs::CoreBPE> {
    (provider_id == crate::providers::OPENAI_CODEX_PROVIDER)
        .then_some(())
        .and_then(|()| {
            tiktoken_rs::bpe_for_model(model)
                .ok()
                .or_else(|| openai_codex_fallback_tokenizer(model))
        })
}

fn openai_codex_fallback_tokenizer(model: &str) -> Option<&'static tiktoken_rs::CoreBPE> {
    let model = model.to_ascii_lowercase();
    let o200k = model.starts_with("gpt-5")
        || model.starts_with("gpt-4.1")
        || model.starts_with("gpt-4o")
        || model.starts_with("gpt-4.5")
        || model.starts_with("o1")
        || model.starts_with("o3")
        || model.starts_with("o4")
        || model.starts_with("codex-");
    o200k.then(tiktoken_rs::o200k_base_singleton)
}

fn tokenizer_count_text_tokens(bpe: &tiktoken_rs::CoreBPE, text: &str) -> usize {
    bpe.encode_with_special_tokens(text).len().max(1)
}

fn tokenizer_count_conversation_item_tokens(
    bpe: &tiktoken_rs::CoreBPE,
    item: &ProviderConversationItem,
) -> usize {
    match item {
        ProviderConversationItem::Message(message) => {
            tokenizer_count_text_tokens(bpe, message.role.as_api_str())
                + tokenizer_count_text_tokens(bpe, &message.content)
                + 4
        }
        ProviderConversationItem::ResponseItem(item) => {
            tokenizer_count_text_tokens(bpe, &item.to_string()) + 4
        }
        ProviderConversationItem::ToolResult(result) => {
            tokenizer_count_text_tokens(bpe, &result.call_id)
                + tokenizer_count_text_tokens(bpe, &result.tool_name)
                + tokenizer_count_text_tokens(bpe, &result.output)
                + 4
        }
        ProviderConversationItem::LegacyReplayNote {
            event_type,
            content,
        } => {
            tokenizer_count_text_tokens(bpe, event_type)
                + tokenizer_count_text_tokens(bpe, content)
                + 4
        }
    }
}

fn fallback_estimate_conversation_item_tokens(item: &ProviderConversationItem) -> usize {
    match item {
        ProviderConversationItem::Message(message) => {
            estimate_messages_tokens(std::slice::from_ref(message))
        }
        ProviderConversationItem::ResponseItem(item) => estimate_text_tokens(&item.to_string()) + 4,
        ProviderConversationItem::ToolResult(result) => {
            estimate_text_tokens(&result.call_id)
                + estimate_text_tokens(&result.tool_name)
                + estimate_text_tokens(&result.output)
                + 4
        }
        ProviderConversationItem::LegacyReplayNote {
            event_type,
            content,
        } => estimate_text_tokens(event_type) + estimate_text_tokens(content) + 4,
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct FileFingerprint {
    pub path: PathBuf,
    pub len: u64,
    pub modified_nanos: u128,
    pub content_hash: u64,
}

impl FileFingerprint {
    pub fn from_path(path: impl AsRef<Path>) -> anyhow::Result<Self> {
        let path = path.as_ref();
        let metadata = fs::metadata(path)?;
        let modified_nanos = metadata
            .modified()?
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let content = fs::read(path)?;
        Ok(Self {
            path: path.to_path_buf(),
            len: metadata.len(),
            modified_nanos,
            content_hash: stable_hash(&content),
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ContextCacheEntry {
    pub key: String,
    pub token_estimate: usize,
    #[serde(default)]
    pub messages: Vec<ChatMessage>,
    #[serde(default)]
    pub input_material: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContextCache {
    root: PathBuf,
}

impl ContextCache {
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }

    pub fn key(
        provider: &str,
        model: &str,
        system_prompt: &str,
        messages: &[ChatMessage],
        files: &[FileFingerprint],
    ) -> String {
        let items = messages
            .iter()
            .cloned()
            .map(ProviderConversationItem::Message)
            .collect::<Vec<_>>();
        Self::key_for_conversation(provider, model, system_prompt, &items, files)
    }

    pub fn key_for_conversation(
        provider: &str,
        model: &str,
        system_prompt: &str,
        conversation_items: &[ProviderConversationItem],
        files: &[FileFingerprint],
    ) -> String {
        let input_material =
            conversation_cache_material(provider, model, system_prompt, conversation_items);
        Self::key_for_material(&input_material, files)
    }

    pub(crate) fn key_for_material(input_material: &str, files: &[FileFingerprint]) -> String {
        if files.is_empty() {
            return digest_material(input_material);
        }
        let mut data = String::from(input_material);
        for file in files {
            push_material_field(&mut data, "file.path", &file.path.display().to_string());
            push_material_field(&mut data, "file.len", &file.len.to_string());
            push_material_field(
                &mut data,
                "file.modified_nanos",
                &file.modified_nanos.to_string(),
            );
            push_material_field(
                &mut data,
                "file.content_hash",
                &file.content_hash.to_string(),
            );
        }
        digest_material(&data)
    }

    pub fn read(&self, key: &str) -> anyhow::Result<Option<ContextCacheEntry>> {
        let path = self.path_for_key(key)?;
        if !path.exists() {
            return Ok(None);
        }
        Ok(Some(serde_json::from_str(&fs::read_to_string(path)?)?))
    }

    pub fn write(&self, entry: &ContextCacheEntry) -> anyhow::Result<()> {
        fs::create_dir_all(&self.root)?;
        let path = self.path_for_key(&entry.key)?;
        atomic_write(&path, serde_json::to_string_pretty(entry)?.as_bytes())?;
        Ok(())
    }

    fn path_for_key(&self, key: &str) -> anyhow::Result<PathBuf> {
        validate_cache_key(key)?;
        let path = self.root.join(format!("{key}.json"));
        let normalized_root = lexical_normalize(&self.root);
        let normalized_path = lexical_normalize(&path);
        if !normalized_path.starts_with(&normalized_root) {
            anyhow::bail!("context cache key escapes cache root");
        }
        Ok(path)
    }
}

fn digest_material(data: &str) -> String {
    let digest = Sha256::digest(data.as_bytes());
    format!("{digest:x}")
}

fn validate_cache_key(key: &str) -> anyhow::Result<()> {
    if key.len() != 64
        || !key
            .chars()
            .all(|ch| ch.is_ascii_digit() || ('a'..='f').contains(&ch))
    {
        anyhow::bail!("invalid context cache key");
    }
    Ok(())
}

fn lexical_normalize(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                normalized.pop();
            }
            other => normalized.push(other.as_os_str()),
        }
    }
    normalized
}

pub fn conversation_cache_material(
    provider: &str,
    model: &str,
    system_prompt: &str,
    conversation_items: &[ProviderConversationItem],
) -> String {
    let mut data = String::new();
    push_material_field(&mut data, "provider", provider);
    push_material_field(&mut data, "model", model);
    push_material_field(&mut data, "system_prompt", system_prompt);
    for item in conversation_items {
        match item {
            ProviderConversationItem::Message(message) => {
                push_material_field(&mut data, "item", "message");
                push_material_field(&mut data, "role", message.role.as_api_str());
                push_material_field(&mut data, "content", &message.content);
            }
            ProviderConversationItem::ResponseItem(value) => {
                push_material_field(&mut data, "item", "response_item");
                push_material_field(&mut data, "value", &canonical_json(value));
            }
            ProviderConversationItem::ToolResult(result) => {
                push_material_field(&mut data, "item", "tool_result");
                push_material_field(&mut data, "call_id", &result.call_id);
                push_material_field(&mut data, "tool_name", &result.tool_name);
                push_material_field(&mut data, "success", &result.success.to_string());
                push_material_field(&mut data, "output", &result.output);
            }
            ProviderConversationItem::LegacyReplayNote {
                event_type,
                content,
            } => {
                push_material_field(&mut data, "item", "legacy_replay_note");
                push_material_field(&mut data, "event_type", event_type);
                push_material_field(&mut data, "content", content);
            }
        }
    }
    data
}

fn push_material_field(data: &mut String, key: &str, value: &str) {
    data.push_str(key);
    data.push('=');
    data.push_str(&value.len().to_string());
    data.push(':');
    data.push_str(value);
    data.push('\n');
}

fn canonical_json(value: &Value) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "null".to_string())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ConversationReplay {
    pub items: Vec<ProviderConversationItem>,
    pub legacy_lossy_events: Vec<String>,
    pub session_read_diagnostics: Vec<SessionReadDiagnostic>,
    pub replay_diagnostics: Vec<String>,
}

const REPLAY_TOOL_RESULT_OUTPUT_CHAR_LIMIT: usize = 24_000;
const REPLAY_JSONL_MAX_LINES: usize = 100_000;
const REPLAY_JSONL_MAX_BYTES: usize = 32 * 1024 * 1024;
const UNCOMMITTED_TURN_PROVIDER_VISIBLE_CHAR_LIMIT: usize = 128_000;
const FAILED_TURN_RECOVERY_SUMMARY_CHAR_LIMIT: usize = 12_000;
const FAILED_TURN_RECOVERY_FIELD_CHAR_LIMIT: usize = 4_000;
const FAILED_TURN_RECOVERY_TOOL_OUTPUT_CHAR_LIMIT: usize = 3_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ConversationReplayLimits {
    max_lines: usize,
    max_bytes: usize,
}

impl Default for ConversationReplayLimits {
    fn default() -> Self {
        Self {
            max_lines: REPLAY_JSONL_MAX_LINES,
            max_bytes: REPLAY_JSONL_MAX_BYTES,
        }
    }
}

pub(crate) fn build_conversation_replay(
    session: Option<&Session>,
) -> anyhow::Result<ConversationReplay> {
    build_conversation_replay_with_limits(session, ConversationReplayLimits::default())
}

fn build_conversation_replay_with_limits(
    session: Option<&Session>,
    limits: ConversationReplayLimits,
) -> anyhow::Result<ConversationReplay> {
    let Some(session) = session else {
        return Ok(ConversationReplay {
            items: Vec::new(),
            legacy_lossy_events: Vec::new(),
            session_read_diagnostics: Vec::new(),
            replay_diagnostics: Vec::new(),
        });
    };
    let mut builder = ConversationReplayBuilder::default();
    let tolerant = session.read_events_tolerant_bounded(limits.max_lines, limits.max_bytes)?;
    let (checkpoint, mut replay_diagnostics) =
        latest_valid_compaction_checkpoint(session.id(), &tolerant.events);
    let start_index = checkpoint
        .as_ref()
        .map(|checkpoint| checkpoint.event_index + 1)
        .unwrap_or(0);
    if let Some(checkpoint) = checkpoint {
        builder.push_compaction_summary(&checkpoint.summary);
    }
    for event in tolerant.events.iter().skip(start_index) {
        builder.push_event(event);
    }
    builder.finish();
    replay_diagnostics.extend(builder.replay_diagnostics);
    Ok(ConversationReplay {
        items: builder.items,
        legacy_lossy_events: builder.legacy_lossy_events,
        session_read_diagnostics: tolerant.diagnostics,
        replay_diagnostics,
    })
}

#[derive(Default)]
struct ConversationReplayBuilder {
    items: Vec<ProviderConversationItem>,
    legacy_lossy_events: Vec<String>,
    replay_diagnostics: Vec<String>,
    pending_assistant: String,
    assistant_chunks_in_current_response: bool,
    exact_provider_call_ids: std::collections::HashSet<String>,
    pending_tool_call_ids: std::collections::HashSet<String>,
    active_turn: Option<ReplayTurn>,
}

#[derive(Default)]
struct ReplayTurn {
    items: Vec<ProviderConversationItem>,
    saw_completed_assistant: bool,
    saw_provider_success_completion: bool,
    saw_provider_failure_diagnostic: bool,
    provider_failure_categories: Vec<&'static str>,
    provider_visible_chars: usize,
    original_provider_visible_chars: usize,
    provider_activity_after_user: bool,
    cwd: Option<PathBuf>,
    tool_call_ids: std::collections::HashSet<String>,
}

impl ConversationReplayBuilder {
    fn push_compaction_summary(&mut self, summary: &str) {
        self.items.push(ProviderConversationItem::Message(ChatMessage::user(
            format!("Session compaction summary. Earlier session events are represented only by this summary:\n\n{summary}"),
        )));
    }

    fn push_event(&mut self, event: &SessionEvent) {
        match event.kind() {
            Some(SessionEventKind::AssistantChunk) => {
                if let Some(text) = event.payload.get("text").and_then(Value::as_str) {
                    if !text.trim().is_empty() {
                        self.pending_assistant.push_str(text);
                        self.assistant_chunks_in_current_response = true;
                    }
                } else {
                    self.push_legacy_note(event);
                }
            }
            Some(SessionEventKind::AssistantOutput)
                if !self.assistant_chunks_in_current_response =>
            {
                if let Some(text) = event.payload.get("text").and_then(Value::as_str) {
                    if let Some(turn) = self.active_turn.as_mut() {
                        turn.saw_completed_assistant = true;
                    }
                    if !text.trim().is_empty() {
                        self.push_message(ChatMessage::assistant(text));
                    }
                } else {
                    self.push_legacy_note(event);
                }
            }
            Some(SessionEventKind::AssistantOutput) => {
                if let Some(turn) = self.active_turn.as_mut() {
                    turn.saw_completed_assistant = true;
                }
            }
            Some(SessionEventKind::UserInput) => {
                self.flush_assistant_chunks();
                self.finalize_active_turn(false);
                self.assistant_chunks_in_current_response = false;
                self.active_turn = Some(ReplayTurn {
                    cwd: Some(event.cwd.clone()),
                    ..ReplayTurn::default()
                });
                if let Some(text) = event.payload.get("text").and_then(Value::as_str) {
                    self.push_message(ChatMessage::user(text));
                } else {
                    self.push_legacy_note(event);
                }
            }
            Some(SessionEventKind::ProviderResponseItem) => {
                self.flush_assistant_chunks();
                if let Some(item) = event.payload.get("item").cloned() {
                    let item_type = item.get("type").and_then(Value::as_str);
                    if item_type == Some("function_call")
                        && let Some(call_id) = item.get("call_id").and_then(Value::as_str)
                    {
                        self.register_tool_call_id(call_id);
                    }
                    if item_type == Some("function_call_output") {
                        let Some(call_id) = item.get("call_id").and_then(Value::as_str) else {
                            self.push_legacy_note(event);
                            return;
                        };
                        if !self.pending_tool_call_ids.remove(call_id) {
                            self.replay_diagnostics.push(format!(
                                "downgraded_orphan_provider_tool_result call_id={}",
                                sanitize_recovery_text(call_id, 256)
                            ));
                            self.push_legacy_note(event);
                            return;
                        }
                    }
                    if provider_response_item_is_success_completion(&item)
                        && let Some(turn) = self.active_turn.as_mut()
                    {
                        turn.saw_provider_success_completion = true;
                    }
                    self.push_replay_item(ProviderConversationItem::ResponseItem(item));
                } else {
                    self.push_legacy_note(event);
                }
            }
            Some(SessionEventKind::ToolCall) => {
                self.flush_assistant_chunks();
                self.push_tool_call(event);
            }
            Some(SessionEventKind::ToolResult) => {
                self.flush_assistant_chunks();
                self.push_tool_result(event);
            }
            Some(SessionEventKind::Compaction | SessionEventKind::ReasoningSummary) => {}
            _ if is_local_only_session_event(event) => {
                if let Some(category) = diagnostic_provider_failure_category(event)
                    && let Some(turn) = self.active_turn.as_mut()
                {
                    turn.saw_provider_failure_diagnostic = true;
                    if !turn.provider_failure_categories.contains(&category) {
                        turn.provider_failure_categories.push(category);
                    }
                }
            }
            _ => {
                self.flush_assistant_chunks();
                self.push_legacy_note(event);
            }
        }
    }

    fn finish(&mut self) {
        self.flush_assistant_chunks();
        self.finalize_active_turn(true);
    }

    fn finalize_active_turn(&mut self, eof: bool) {
        let Some(turn) = self.active_turn.take() else {
            return;
        };
        for call_id in &turn.tool_call_ids {
            self.pending_tool_call_ids.remove(call_id);
            self.exact_provider_call_ids.remove(call_id);
        }
        let committed = turn.saw_completed_assistant || turn.saw_provider_success_completion;
        let oversized =
            turn.original_provider_visible_chars > UNCOMMITTED_TURN_PROVIDER_VISIBLE_CHAR_LIMIT;
        if committed {
            self.items.extend(turn.items);
        } else if turn.provider_activity_after_user {
            if turn.saw_provider_failure_diagnostic {
                if let Some(summary) = failed_turn_recovery_summary(&turn, oversized) {
                    let summary_chars = summary.chars().count();
                    self.items
                        .push(ProviderConversationItem::Message(ChatMessage::user(
                            summary,
                        )));
                    self.replay_diagnostics.push(format!(
                        "recovered_failed_historical_turn provider_failure=true oversized={} chars={} limit={} summary_chars={}",
                        oversized,
                        turn.original_provider_visible_chars,
                        UNCOMMITTED_TURN_PROVIDER_VISIBLE_CHAR_LIMIT,
                        summary_chars
                    ));
                } else {
                    self.replay_diagnostics.push(format!(
                        "skipped_failed_historical_turn provider_failure=true oversized={} chars={} limit={}",
                        oversized,
                        turn.original_provider_visible_chars,
                        UNCOMMITTED_TURN_PROVIDER_VISIBLE_CHAR_LIMIT
                    ));
                }
            } else if oversized {
                self.replay_diagnostics.push(format!(
                    "skipped_failed_historical_turn provider_failure=false oversized=true chars={} limit={}",
                    turn.original_provider_visible_chars,
                    UNCOMMITTED_TURN_PROVIDER_VISIBLE_CHAR_LIMIT
                ));
            } else if eof {
                self.replay_diagnostics.push(format!(
                    "dropped_uncommitted_eof_provider_activity chars={}",
                    turn.original_provider_visible_chars
                ));
            }
            if eof && !turn.saw_provider_failure_diagnostic && !oversized {
                self.items.extend(pending_user_only_items(&turn.items));
            }
        } else if turn.saw_provider_failure_diagnostic || oversized {
            self.replay_diagnostics.push(format!(
                "skipped_failed_historical_user_only_turn provider_failure={} oversized={} chars={} limit={}",
                turn.saw_provider_failure_diagnostic,
                oversized,
                turn.original_provider_visible_chars,
                UNCOMMITTED_TURN_PROVIDER_VISIBLE_CHAR_LIMIT
            ));
        } else {
            self.items.extend(turn.items);
        }
    }

    fn push_message(&mut self, message: ChatMessage) {
        self.push_replay_item(ProviderConversationItem::Message(message));
    }

    fn push_replay_item(&mut self, item: ProviderConversationItem) {
        if let Some(turn) = self.active_turn.as_mut() {
            if !matches!(
                item,
                ProviderConversationItem::Message(ChatMessage {
                    role: crate::providers::MessageRole::User,
                    ..
                })
            ) {
                turn.provider_activity_after_user = true;
            }
            let visible_chars = replay_item_visible_chars(&item);
            turn.provider_visible_chars = turn.provider_visible_chars.saturating_add(visible_chars);
            turn.original_provider_visible_chars = turn
                .original_provider_visible_chars
                .saturating_add(visible_chars);
            turn.items.push(item);
        } else {
            self.items.push(item);
        }
    }

    fn flush_assistant_chunks(&mut self) {
        if self.pending_assistant.trim().is_empty() {
            self.pending_assistant.clear();
            return;
        }
        let text = std::mem::take(&mut self.pending_assistant);
        self.push_message(ChatMessage::assistant(text));
    }

    fn register_tool_call_id(&mut self, call_id: &str) {
        self.exact_provider_call_ids.insert(call_id.to_string());
        self.pending_tool_call_ids.insert(call_id.to_string());
        if let Some(turn) = self.active_turn.as_mut() {
            turn.tool_call_ids.insert(call_id.to_string());
        }
    }

    fn push_tool_call(&mut self, event: &SessionEvent) {
        let Some(call_id) = event.payload.get("id").and_then(Value::as_str) else {
            self.push_legacy_note(event);
            return;
        };
        if call_id.trim().is_empty() || self.exact_provider_call_ids.contains(call_id) {
            return;
        }
        let Some(name) = event.payload.get("name").and_then(Value::as_str) else {
            self.push_legacy_note(event);
            return;
        };
        let arguments = event
            .payload
            .get("arguments")
            .cloned()
            .unwrap_or(Value::Null);
        self.register_tool_call_id(call_id);
        self.push_replay_item(ProviderConversationItem::ResponseItem(json!({
            "type": "function_call",
            "call_id": call_id,
            "name": name,
            "arguments": arguments_json_text(&arguments),
            "status": "completed",
        })));
    }

    fn push_tool_result(&mut self, event: &SessionEvent) {
        let Some(call_id) = event.payload.get("call_id").and_then(Value::as_str) else {
            self.push_legacy_note(event);
            return;
        };
        if call_id.trim().is_empty() {
            self.push_legacy_note(event);
            return;
        }
        if !self.pending_tool_call_ids.remove(call_id) {
            self.replay_diagnostics.push(format!(
                "downgraded_orphan_session_tool_result call_id={}",
                sanitize_recovery_text(call_id, 256)
            ));
            self.push_legacy_note(event);
            return;
        }
        let result = &event.payload["result"];
        let output = result
            .get("content")
            .and_then(Value::as_str)
            .or_else(|| result.get("output").and_then(Value::as_str));
        let Some(output) = output else {
            self.push_legacy_note(event);
            return;
        };
        let tool_name = result
            .get("tool_name")
            .and_then(Value::as_str)
            .unwrap_or("unknown")
            .to_string();
        let success = result
            .get("success")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let original_chars = output.chars().count();
        let output = compact_historical_tool_output(output, &tool_name, success);
        if original_chars > REPLAY_TOOL_RESULT_OUTPUT_CHAR_LIMIT {
            self.replay_diagnostics.push(format!(
                "compacted_historical_tool_result_output tool={tool_name} success={success} chars={original_chars} limit={REPLAY_TOOL_RESULT_OUTPUT_CHAR_LIMIT}"
            ));
        }
        self.push_tool_result_item(
            ProviderToolResult {
                call_id: call_id.to_string(),
                tool_name,
                success,
                output,
            },
            original_chars,
        );
    }

    fn push_tool_result_item(&mut self, result: ProviderToolResult, original_chars: usize) {
        let item = ProviderConversationItem::ToolResult(result);
        if let Some(turn) = self.active_turn.as_mut() {
            turn.provider_activity_after_user = true;
            turn.provider_visible_chars = turn
                .provider_visible_chars
                .saturating_add(replay_item_visible_chars(&item));
            turn.original_provider_visible_chars = turn
                .original_provider_visible_chars
                .saturating_add(original_chars);
            turn.items.push(item);
        } else {
            self.items.push(item);
        }
    }

    fn push_legacy_note(&mut self, event: &SessionEvent) {
        let content = event_line(event);
        self.legacy_lossy_events.push(event.event_type.clone());
        self.push_replay_item(ProviderConversationItem::LegacyReplayNote {
            event_type: event.event_type.clone(),
            content,
        });
    }
}

fn pending_user_only_items(items: &[ProviderConversationItem]) -> Vec<ProviderConversationItem> {
    items
        .iter()
        .filter_map(|item| match item {
            ProviderConversationItem::Message(message)
                if message.role == crate::providers::MessageRole::User =>
            {
                Some(ProviderConversationItem::Message(message.clone()))
            }
            _ => None,
        })
        .collect()
}

fn arguments_json_text(arguments: &Value) -> String {
    match arguments {
        Value::String(text) => text.clone(),
        value => value.to_string(),
    }
}

fn provider_response_item_is_success_completion(item: &Value) -> bool {
    let item_type = item.get("type").and_then(Value::as_str);
    let status = item.get("status").and_then(Value::as_str);
    matches!(
        status,
        Some("completed" | "complete" | "succeeded" | "success")
    ) && matches!(
        item_type,
        Some("message" | "output_text" | "assistant_message")
    )
}

fn diagnostic_provider_failure_category(event: &SessionEvent) -> Option<&'static str> {
    if event.kind() != Some(SessionEventKind::Diagnostic) {
        return None;
    }
    let text = event.payload.to_string().to_ascii_lowercase();
    if [
        "request or response body error",
        "request body",
        "response body",
        "failed to read provider error body",
    ]
    .iter()
    .any(|needle| text.contains(needle))
    {
        return Some("provider_body_error");
    }
    if text.contains("response.failed") || text.contains("failed or incomplete response") {
        return Some("provider_response_failed");
    }
    if text.contains("response.incomplete") || text.contains("incomplete response") {
        return Some("provider_response_incomplete");
    }
    if text.contains("provider stream no semantic progress before timeout") {
        return Some("provider_stream_timeout");
    }
    if text.contains("provider stream ended") {
        return Some("provider_stream_ended");
    }
    None
}

fn failed_turn_recovery_summary(turn: &ReplayTurn, oversized: bool) -> Option<String> {
    if turn.items.is_empty() {
        return None;
    }
    let mut summary = String::new();
    summary.push_str(
        "Session recovery summary for failed historical turn; not exact structured replay.\n",
    );
    summary.push_str(
        "Structured tool calls/results from this failed turn were not replayed; use this as best-effort context only.\n",
    );
    if let Some(last_category) = turn.provider_failure_categories.last() {
        summary.push_str("Last diagnostic/error category: ");
        summary.push_str(last_category);
        summary.push('\n');
    }
    if !turn.provider_failure_categories.is_empty() {
        summary.push_str("Diagnostic categories: ");
        summary.push_str(&turn.provider_failure_categories.join(", "));
        summary.push('\n');
    }
    if let Some(cwd) = &turn.cwd {
        summary.push_str("CWD: ");
        summary.push_str(&sanitize_recovery_text(
            &cwd.display().to_string(),
            FAILED_TURN_RECOVERY_FIELD_CHAR_LIMIT,
        ));
        summary.push('\n');
    }

    let objectives = failed_turn_user_objectives(&turn.items);
    if !objectives.is_empty() {
        summary.push_str("User objective(s):\n");
        for objective in objectives {
            summary.push_str("- ");
            summary.push_str(&sanitize_recovery_text(
                &objective,
                FAILED_TURN_RECOVERY_FIELD_CHAR_LIMIT,
            ));
            summary.push('\n');
        }
    }

    let tool_results = failed_turn_tool_results(&turn.items);
    if !tool_results.is_empty() {
        summary.push_str("Tool/subagent results:\n");
        for result in tool_results {
            summary.push_str("- tool=");
            summary.push_str(&sanitize_recovery_text(&result.tool_name, 256));
            summary.push_str(" success=");
            summary.push_str(&result.success.to_string());
            summary.push('\n');
            if oversized {
                summary.push_str(
                    "  output: [omitted because failed turn exceeded recovery safety limit]\n",
                );
            } else {
                summary.push_str("  output:\n");
                summary.push_str(&indent_recovery_block(&sanitize_recovery_text(
                    &result.output,
                    FAILED_TURN_RECOVERY_TOOL_OUTPUT_CHAR_LIMIT,
                )));
            }
        }
    }

    let tool_calls_without_results = failed_turn_tool_calls_without_results(&turn.items);
    if !tool_calls_without_results.is_empty() {
        summary.push_str("Tool calls without recovered result:\n");
        for name in tool_calls_without_results {
            summary.push_str("- tool=");
            summary.push_str(&sanitize_recovery_text(&name, 256));
            summary.push('\n');
        }
    }

    let legacy_notes = failed_turn_legacy_notes(&turn.items);
    if !legacy_notes.is_empty() {
        summary.push_str("Downgraded/orphan session events:\n");
        for note in legacy_notes {
            summary.push_str("- ");
            summary.push_str(&sanitize_recovery_text(
                &note,
                FAILED_TURN_RECOVERY_FIELD_CHAR_LIMIT,
            ));
            summary.push('\n');
        }
    }

    summary.push_str(
        "Pending next action: Continue from this recovered context and the later user prompt.\n",
    );
    let summary = sanitize_recovery_text(&summary, FAILED_TURN_RECOVERY_SUMMARY_CHAR_LIMIT);
    if summary.trim().is_empty() {
        None
    } else {
        Some(summary)
    }
}

fn failed_turn_user_objectives(items: &[ProviderConversationItem]) -> Vec<String> {
    items
        .iter()
        .filter_map(|item| match item {
            ProviderConversationItem::Message(message)
                if message.role == crate::providers::MessageRole::User =>
            {
                Some(message.content.clone())
            }
            _ => None,
        })
        .collect()
}

fn failed_turn_tool_results(items: &[ProviderConversationItem]) -> Vec<&ProviderToolResult> {
    items
        .iter()
        .filter_map(|item| match item {
            ProviderConversationItem::ToolResult(result) => Some(result),
            _ => None,
        })
        .collect()
}

fn failed_turn_tool_calls_without_results(items: &[ProviderConversationItem]) -> Vec<String> {
    let result_call_ids = items
        .iter()
        .filter_map(|item| match item {
            ProviderConversationItem::ToolResult(result) => Some(result.call_id.as_str()),
            _ => None,
        })
        .collect::<std::collections::HashSet<_>>();
    items
        .iter()
        .filter_map(|item| match item {
            ProviderConversationItem::ResponseItem(value)
                if value.get("type").and_then(Value::as_str) == Some("function_call") =>
            {
                let call_id = value
                    .get("call_id")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                if result_call_ids.contains(call_id) {
                    None
                } else {
                    value
                        .get("name")
                        .and_then(Value::as_str)
                        .map(ToString::to_string)
                }
            }
            _ => None,
        })
        .collect()
}

fn failed_turn_legacy_notes(items: &[ProviderConversationItem]) -> Vec<String> {
    items
        .iter()
        .filter_map(|item| match item {
            ProviderConversationItem::LegacyReplayNote {
                event_type,
                content,
            } => Some(format!("{event_type}: {content}")),
            _ => None,
        })
        .collect()
}

fn indent_recovery_block(text: &str) -> String {
    let mut indented = text
        .lines()
        .map(|line| format!("    {line}"))
        .collect::<Vec<_>>()
        .join("\n");
    indented.push('\n');
    indented
}

fn sanitize_recovery_text(text: &str, char_limit: usize) -> String {
    let normalized = text
        .chars()
        .map(|ch| {
            if ch.is_control() && !matches!(ch, '\n' | '\t') {
                ' '
            } else {
                ch
            }
        })
        .collect::<String>();
    let redacted = redact_sensitive_text(normalized.trim());
    limit_recovery_chars(&redacted, char_limit)
}

fn limit_recovery_chars(text: &str, char_limit: usize) -> String {
    let char_count = text.chars().count();
    if char_count <= char_limit {
        return text.to_string();
    }
    let head = char_limit.saturating_sub(160);
    let prefix: String = text.chars().take(head).collect();
    format!(
        "{prefix}\n[recovery summary truncated: original_chars={char_count} limit={char_limit}]"
    )
}

fn replay_item_visible_chars(item: &ProviderConversationItem) -> usize {
    match item {
        ProviderConversationItem::Message(message) => message.content.chars().count(),
        ProviderConversationItem::ResponseItem(value) => canonical_json(value).chars().count(),
        ProviderConversationItem::ToolResult(result) => result.output.chars().count(),
        ProviderConversationItem::LegacyReplayNote { content, .. } => content.chars().count(),
    }
}

fn compact_historical_tool_output(output: &str, tool_name: &str, success: bool) -> String {
    let original_chars = output.chars().count();
    if original_chars <= REPLAY_TOOL_RESULT_OUTPUT_CHAR_LIMIT {
        return output.to_string();
    }

    let edge_chars = REPLAY_TOOL_RESULT_OUTPUT_CHAR_LIMIT / 4;
    let prefix: String = output.chars().take(edge_chars).collect();
    let suffix: String = output
        .chars()
        .rev()
        .take(edge_chars)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    format!(
        "[historical replay compacted tool result: tool={tool_name} success={success} original_chars={original_chars} limit={REPLAY_TOOL_RESULT_OUTPUT_CHAR_LIMIT}]\n{prefix}\n[... historical replay output omitted ...]\n{suffix}"
    )
}

pub fn recent_events_context(
    session: &Session,
    keep_recent_tokens: usize,
) -> anyhow::Result<String> {
    let mut selected = Vec::new();
    let mut tokens = 0;
    for event in session
        .read_recent_events_tolerant(10_000, 2 * 1024 * 1024)?
        .events
        .into_iter()
        .rev()
    {
        if !is_provider_visible_session_event(&event) {
            continue;
        }
        let line = event_line(&event);
        let line_tokens = estimate_text_tokens(&line);
        if !selected.is_empty() && tokens + line_tokens > keep_recent_tokens {
            break;
        }
        tokens += line_tokens;
        selected.push(line);
    }
    selected.reverse();
    Ok(selected.join("\n"))
}

fn is_provider_visible_session_event(event: &SessionEvent) -> bool {
    !is_local_only_session_event(event) && event.kind() != Some(SessionEventKind::ReasoningSummary)
}

fn is_local_only_session_event(event: &SessionEvent) -> bool {
    event.kind().is_some_and(SessionEventKind::is_local_only)
}

fn event_line(event: &SessionEvent) -> String {
    let compact_payload = if let Some(text) = event.payload.get("text").and_then(Value::as_str) {
        text.to_string()
    } else if let Some(message) = event.payload.get("message").and_then(Value::as_str) {
        message.to_string()
    } else {
        event.payload.to_string()
    };
    format!(
        "{}: {}",
        event.event_type,
        compact_payload.replace('\n', "\\n")
    )
}

fn stable_hash(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf29ce484222325_u64;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn token_estimator_uses_usage_or_chars_fallback() {
        assert_eq!(estimate_text_tokens("abcd"), 1);
        assert_eq!(estimate_text_tokens("abcde"), 2);
        assert_eq!(
            usage_input_tokens(&Usage {
                input: 42,
                ..Usage::default()
            }),
            42
        );
    }

    #[test]
    fn context_tokenizer_openai_codex_model_uses_tiktoken() {
        let request = ProviderRequest::from_conversation(
            "gpt-5.5",
            vec![ProviderConversationItem::Message(ChatMessage::user(
                "hello world from tokenizer",
            ))],
        );

        let projected = project_provider_request_input_tokens(
            crate::providers::OPENAI_CODEX_PROVIDER,
            &request,
        );

        assert_eq!(projected.source, ContextUsageSource::TokenizerEstimate);
        assert!(projected.tokens > 0);
        assert_ne!(
            projected.tokens,
            estimate_provider_request_input_tokens(&request)
        );
    }

    #[test]
    fn context_tokenizer_unknown_provider_uses_fallback_estimate() {
        let request = ProviderRequest::from_conversation(
            "unknown-model",
            vec![ProviderConversationItem::Message(ChatMessage::user(
                "hello",
            ))],
        );

        let projected = project_provider_request_input_tokens("local-ai", &request);

        assert_eq!(projected.source, ContextUsageSource::FallbackEstimate);
        assert_eq!(
            projected.tokens,
            estimate_provider_request_input_tokens(&request)
        );
    }

    #[test]
    fn context_tokenizer_counts_request_item_variants_without_panic() {
        let request = ProviderRequest::from_conversation(
            "gpt-5.5",
            vec![
                ProviderConversationItem::Message(ChatMessage::system("system")),
                ProviderConversationItem::ResponseItem(json!({
                    "type": "function_call",
                    "call_id": "call_1",
                    "name": "read",
                    "arguments": "{}"
                })),
                ProviderConversationItem::ToolResult(ProviderToolResult {
                    call_id: "call_1".to_string(),
                    tool_name: "read".to_string(),
                    success: true,
                    output: "file text".to_string(),
                }),
                ProviderConversationItem::LegacyReplayNote {
                    event_type: "legacy".to_string(),
                    content: "payload".to_string(),
                },
            ],
        );

        let projected = project_provider_request_input_tokens(
            crate::providers::OPENAI_CODEX_PROVIDER,
            &request,
        );
        let text_projection = project_text_tokens(
            crate::providers::OPENAI_CODEX_PROVIDER,
            "gpt-5.5",
            "assistant output",
        );

        assert_eq!(projected.source, ContextUsageSource::TokenizerEstimate);
        assert!(projected.tokens > 0);
        assert_eq!(
            text_projection.source,
            ContextUsageSource::TokenizerProjection
        );
        assert!(text_projection.tokens > 0);
    }

    #[test]
    fn context_cache_key_is_provider_aware() {
        let messages = vec![ChatMessage::user("hello")];
        let openai = ContextCache::key("openai", "m", "sys", &messages, &[]);
        let codex = ContextCache::key("openai-codex", "m", "sys", &messages, &[]);
        assert_ne!(openai, codex);
    }

    #[test]
    fn context_cache_material_key_matches_conversation_key_for_multi_tool_conversation() {
        let temp = TempDir::new().unwrap();
        let file = temp.path().join("a.txt");
        fs::write(&file, "one").unwrap();
        let fingerprint = FileFingerprint::from_path(&file).unwrap();
        let items = vec![
            ProviderConversationItem::Message(ChatMessage::user("inspect files")),
            ProviderConversationItem::ResponseItem(json!({
                "type": "function_call",
                "call_id": "call_1",
                "name": "read",
                "arguments": "{\"path\":\"a.txt\"}",
            })),
            ProviderConversationItem::ToolResult(ProviderToolResult {
                call_id: "call_1".to_string(),
                tool_name: "read".to_string(),
                success: true,
                output: "one".to_string(),
            }),
            ProviderConversationItem::ResponseItem(json!({
                "type": "function_call",
                "call_id": "call_2",
                "name": "read",
                "arguments": "{\"path\":\"b.txt\"}",
            })),
            ProviderConversationItem::ToolResult(ProviderToolResult {
                call_id: "call_2".to_string(),
                tool_name: "read".to_string(),
                success: false,
                output: "missing".to_string(),
            }),
        ];
        let material = conversation_cache_material("p", "m", "sys", &items);

        assert_eq!(
            ContextCache::key_for_material(&material, std::slice::from_ref(&fingerprint)),
            ContextCache::key_for_conversation("p", "m", "sys", &items, &[fingerprint])
        );
    }

    #[test]
    fn cache_key_is_stable_and_invalidates_on_file_change() {
        let temp = TempDir::new().unwrap();
        let file = temp.path().join("a.txt");
        fs::write(&file, "one").unwrap();
        let fp1 = FileFingerprint::from_path(&file).unwrap();
        let messages = vec![ChatMessage::user("hello")];
        let key1 = ContextCache::key("p", "m", "sys", &messages, std::slice::from_ref(&fp1));
        let key2 = ContextCache::key("p", "m", "sys", &messages, &[fp1]);
        assert_eq!(key1, key2);
        fs::write(&file, "two").unwrap();
        let fp2 = FileFingerprint::from_path(&file).unwrap();
        let key3 = ContextCache::key("p", "m", "sys", &messages, &[fp2]);
        assert_ne!(key1, key3);
    }

    #[test]
    fn cache_read_write_round_trip() {
        let temp = TempDir::new().unwrap();
        let cache = ContextCache::new(temp.path().join("cache"));
        let key = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        let entry = ContextCacheEntry {
            key: key.to_string(),
            token_estimate: 3,
            messages: vec![ChatMessage::user("hi")],
            input_material: String::new(),
        };
        assert!(cache.read(key).unwrap().is_none());
        cache.write(&entry).unwrap();
        assert_eq!(cache.read(key).unwrap(), Some(entry));
    }

    #[test]
    fn context_cache_key_is_sha256_hex() {
        let key = ContextCache::key("p", "m", "sys", &[ChatMessage::user("hi")], &[]);
        assert_eq!(key.len(), 64);
        assert!(
            key.chars()
                .all(|ch| ch.is_ascii_hexdigit() && !ch.is_ascii_uppercase())
        );
    }

    #[test]
    fn cache_accepts_valid_generated_key_round_trip() {
        let temp = TempDir::new().unwrap();
        let cache = ContextCache::new(temp.path().join("cache"));
        let key = ContextCache::key("p", "m", "sys", &[ChatMessage::user("hi")], &[]);
        let entry = ContextCacheEntry {
            key: key.clone(),
            token_estimate: 1,
            messages: vec![ChatMessage::user("hi")],
            input_material: String::new(),
        };
        cache.write(&entry).unwrap();
        assert_eq!(cache.read(&key).unwrap(), Some(entry));
    }

    #[test]
    fn cache_rejects_traversal_keys() {
        let temp = TempDir::new().unwrap();
        let cache = ContextCache::new(temp.path().join("cache"));
        for key in ["", "..", "../escape", "abc/def", "not-hex-value"] {
            assert!(cache.read(key).is_err(), "accepted {key}");
        }
    }

    #[test]
    fn cache_rejects_absolute_or_prefixed_keys() {
        let temp = TempDir::new().unwrap();
        let cache = ContextCache::new(temp.path().join("cache"));
        for key in [
            "/tmp/escape",
            "C:\\escape",
            "0123456789abcdeg0123456789abcdef0123456789abcdef0123456789abcdef",
            "ABCDEF0123456789abcdef0123456789abcdef0123456789abcdef0123456789",
        ] {
            assert!(cache.read(key).is_err(), "accepted {key}");
        }
    }

    #[test]
    fn full_conversation_replay_reads_all_provider_visible_events_in_order() {
        let temp = TempDir::new().unwrap();
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        let call_item = json!({
            "type": "function_call",
            "call_id": "call_1",
            "name": "read",
            "arguments": "{\"path\":\"a.txt\"}",
            "status": "completed"
        });
        for (event_type, payload) in [
            ("user_input", json!({"text":"old request"})),
            ("assistant_chunk", json!({"text":"I'll read."})),
            ("assistant_output", json!({"text":"I'll read."})),
            ("provider_response_item", json!({"item": call_item.clone()})),
            (
                "tool_call",
                json!({"id":"call_1","name":"read","arguments":{"path":"a.txt"}}),
            ),
            (
                "tool_result",
                json!({"call_id":"call_1","result":{"tool_name":"read","success":true,"content":"file contents"}}),
            ),
            ("assistant_chunk", json!({"text":"Found it."})),
            ("assistant_output", json!({"text":"I'll read.Found it."})),
            ("user_input", json!({"text":"next request"})),
        ] {
            session
                .append(&SessionEvent::new(
                    event_type,
                    session.id().to_string(),
                    temp.path().to_path_buf(),
                    payload,
                ))
                .unwrap();
        }

        let replay = build_conversation_replay(Some(&session)).unwrap();
        assert_eq!(replay.legacy_lossy_events, Vec::<String>::new());
        assert!(matches!(
            &replay.items[0],
            ProviderConversationItem::Message(message)
                if message.role == crate::providers::MessageRole::User && message.content == "old request"
        ));
        assert!(matches!(
            &replay.items[1],
            ProviderConversationItem::Message(message)
                if message.role == crate::providers::MessageRole::Assistant && message.content == "I'll read."
        ));
        assert_eq!(
            replay.items[2],
            ProviderConversationItem::ResponseItem(call_item)
        );
        assert!(matches!(
            &replay.items[3],
            ProviderConversationItem::ToolResult(result)
                if result.call_id == "call_1" && result.output == "file contents"
        ));
        assert!(matches!(
            &replay.items[4],
            ProviderConversationItem::Message(message)
                if message.role == crate::providers::MessageRole::Assistant && message.content == "Found it."
        ));
        assert!(matches!(
            &replay.items[5],
            ProviderConversationItem::Message(message)
                if message.role == crate::providers::MessageRole::User && message.content == "next request"
        ));
    }

    #[test]
    fn conversation_replay_downgrades_orphan_tool_results_without_structured_replay() {
        let temp = TempDir::new().unwrap();
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        for (event_type, payload) in [
            ("user_input", json!({"text":"old request"})),
            (
                "tool_result",
                json!({"call_id":"orphan_call","result":{"tool_name":"read","success":true,"content":"orphan output"}}),
            ),
            (
                "provider_response_item",
                json!({"item":{"type":"function_call_output","call_id":"orphan_provider","output":"provider orphan"}}),
            ),
            ("assistant_output", json!({"text":"done"})),
        ] {
            session
                .append(&SessionEvent::new(
                    event_type,
                    session.id().to_string(),
                    temp.path().to_path_buf(),
                    payload,
                ))
                .unwrap();
        }

        let replay = build_conversation_replay(Some(&session)).unwrap();
        assert!(replay.items.iter().any(|item| matches!(
            item,
            ProviderConversationItem::LegacyReplayNote { event_type, content }
                if event_type == "tool_result" && content.contains("orphan output")
        )));
        assert!(replay.items.iter().any(|item| matches!(
            item,
            ProviderConversationItem::LegacyReplayNote { event_type, content }
                if event_type == "provider_response_item" && content.contains("provider orphan")
        )));
        assert!(!replay.items.iter().any(|item| matches!(
            item,
            ProviderConversationItem::ToolResult(result) if result.call_id == "orphan_call"
        )));
        assert!(!replay.items.iter().any(|item| matches!(
            item,
            ProviderConversationItem::ResponseItem(value)
                if value.get("type").and_then(Value::as_str) == Some("function_call_output")
        )));
        assert!(
            replay
                .replay_diagnostics
                .iter()
                .any(|message| message.contains("downgraded_orphan_session_tool_result"))
        );
        assert!(
            replay
                .replay_diagnostics
                .iter()
                .any(|message| message.contains("downgraded_orphan_provider_tool_result"))
        );
    }

    #[test]
    fn conversation_replay_downgrades_orphan_tool_result_with_call_id() {
        let temp = TempDir::new().unwrap();
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        for (event_type, payload) in [
            ("user_input", json!({"text":"old request"})),
            (
                "tool_call",
                json!({"id":"call_1","name":"read","arguments":{"path":"a.txt"}}),
            ),
            (
                "tool_result",
                json!({"call_id":"call_1","result":{"tool_name":"read","success":true,"content":"matched output"}}),
            ),
            (
                "tool_result",
                json!({"call_id":"call_1","result":{"tool_name":"read","success":true,"content":"orphan duplicate output"}}),
            ),
            ("assistant_output", json!({"text":"done"})),
        ] {
            session
                .append(&SessionEvent::new(
                    event_type,
                    session.id().to_string(),
                    temp.path().to_path_buf(),
                    payload,
                ))
                .unwrap();
        }

        let replay = build_conversation_replay(Some(&session)).unwrap();
        let structured_results = replay
            .items
            .iter()
            .filter(|item| {
                matches!(
                    item,
                    ProviderConversationItem::ToolResult(result) if result.call_id == "call_1"
                )
            })
            .count();

        assert_eq!(structured_results, 1);
        assert!(replay.items.iter().any(|item| matches!(
            item,
            ProviderConversationItem::ToolResult(result)
                if result.output == "matched output"
        )));
        assert!(replay.items.iter().any(|item| matches!(
            item,
            ProviderConversationItem::LegacyReplayNote { event_type, content }
                if event_type == "tool_result" && content.contains("orphan duplicate output")
        )));
        assert!(replay.replay_diagnostics.iter().any(|message| {
            message.contains("downgraded_orphan_session_tool_result") && message.contains("call_1")
        }));
    }

    #[test]
    fn full_conversation_replay_excludes_local_only_session_events() {
        let temp = TempDir::new().unwrap();
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        for event_type in [
            "hook_diagnostic",
            "hook_lifecycle",
            "context_cache",
            "session_title",
            "diagnostic",
        ] {
            session
                .append(&SessionEvent::new(
                    event_type,
                    session.id().to_string(),
                    temp.path().to_path_buf(),
                    json!({"message":"LOCAL_ONLY_MARKER"}),
                ))
                .unwrap();
        }
        session
            .append(&SessionEvent::new(
                "user_input",
                session.id().to_string(),
                temp.path().to_path_buf(),
                json!({"text":"visible"}),
            ))
            .unwrap();

        let replay = build_conversation_replay(Some(&session)).unwrap();
        let material = conversation_cache_material("p", "m", "sys", &replay.items);
        assert!(material.contains("visible"));
        assert!(!material.contains("LOCAL_ONLY_MARKER"));
    }

    #[test]
    fn conversation_replay_ignores_reasoning_summary_but_keeps_reasoning_item() {
        let temp = TempDir::new().unwrap();
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        let reasoning_item = json!({
            "id":"rs_1",
            "type":"reasoning",
            "summary":[{"type":"summary_text","text":"provider summary"}],
            "encrypted_content":"opaque"
        });
        for (event_type, payload) in [
            ("user_input", json!({"text":"hello"})),
            ("reasoning_summary", json!({"text":"provider summary"})),
            (
                "provider_response_item",
                json!({"item": reasoning_item.clone()}),
            ),
            ("assistant_output", json!({"text":"answer"})),
        ] {
            session
                .append(&SessionEvent::new(
                    event_type,
                    session.id().to_string(),
                    temp.path().to_path_buf(),
                    payload,
                ))
                .unwrap();
        }

        let replay = build_conversation_replay(Some(&session)).unwrap();
        let material = conversation_cache_material("p", "m", "sys", &replay.items);

        assert!(!material.contains("reasoning_summary"));
        assert!(replay.items.iter().any(|item| matches!(
            item,
            ProviderConversationItem::ResponseItem(value)
                if value.get("encrypted_content").and_then(Value::as_str) == Some("opaque")
        )));
    }

    #[test]
    fn legacy_text_only_session_replays_best_effort() {
        let temp = TempDir::new().unwrap();
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        for (event_type, payload) in [
            ("user_input", json!({"text":"hello"})),
            ("assistant_output", json!({"text":"hi there"})),
        ] {
            session
                .append(&SessionEvent::new(
                    event_type,
                    session.id().to_string(),
                    temp.path().to_path_buf(),
                    payload,
                ))
                .unwrap();
        }

        let replay = build_conversation_replay(Some(&session)).unwrap();
        assert_eq!(replay.legacy_lossy_events, Vec::<String>::new());
        assert!(matches!(
            &replay.items[0],
            ProviderConversationItem::Message(message)
                if message.role == crate::providers::MessageRole::User && message.content == "hello"
        ));
        assert!(matches!(
            &replay.items[1],
            ProviderConversationItem::Message(message)
                if message.role == crate::providers::MessageRole::Assistant && message.content == "hi there"
        ));
    }

    #[test]
    fn conversation_replay_skips_whitespace_only_assistant_messages() {
        let temp = TempDir::new().unwrap();
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        for (event_type, payload) in [
            ("user_input", json!({"text":"hello"})),
            ("assistant_chunk", json!({"text":"\n\n"})),
            ("assistant_output", json!({"text":"\n\n"})),
            ("user_input", json!({"text":"next"})),
            ("assistant_output", json!({"text":"\nvisible\n"})),
        ] {
            session
                .append(&SessionEvent::new(
                    event_type,
                    session.id().to_string(),
                    temp.path().to_path_buf(),
                    payload,
                ))
                .unwrap();
        }

        let replay = build_conversation_replay(Some(&session)).unwrap();

        assert_eq!(replay.legacy_lossy_events, Vec::<String>::new());
        assert_eq!(replay.items.len(), 3);
        assert!(matches!(
            &replay.items[0],
            ProviderConversationItem::Message(message)
                if message.role == crate::providers::MessageRole::User && message.content == "hello"
        ));
        assert!(matches!(
            &replay.items[1],
            ProviderConversationItem::Message(message)
                if message.role == crate::providers::MessageRole::User && message.content == "next"
        ));
        assert!(matches!(
            &replay.items[2],
            ProviderConversationItem::Message(message)
                if message.role == crate::providers::MessageRole::Assistant && message.content == "\nvisible\n"
        ));
    }

    #[test]
    fn legacy_lossy_tool_event_is_marked_not_exact() {
        let temp = TempDir::new().unwrap();
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        session
            .append(&SessionEvent::new(
                "tool_result",
                session.id().to_string(),
                temp.path().to_path_buf(),
                json!({"result":{"tool_name":"read","success":true,"content":"orphan"}}),
            ))
            .unwrap();

        let replay = build_conversation_replay(Some(&session)).unwrap();
        assert_eq!(replay.legacy_lossy_events, vec!["tool_result"]);
        assert!(matches!(
            &replay.items[0],
            ProviderConversationItem::LegacyReplayNote { event_type, content }
                if event_type == "tool_result" && content.contains("orphan")
        ));
    }

    #[test]
    fn unknown_provider_visible_legacy_event_becomes_replay_note() {
        let temp = TempDir::new().unwrap();
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        session
            .append(&SessionEvent::new(
                "context_compaction",
                session.id().to_string(),
                temp.path().to_path_buf(),
                json!({"summary":"old compacted facts"}),
            ))
            .unwrap();
        session
            .append(&SessionEvent::new(
                "user_input",
                session.id().to_string(),
                temp.path().to_path_buf(),
                json!({"text":"new request"}),
            ))
            .unwrap();

        let replay = build_conversation_replay(Some(&session)).unwrap();

        assert_eq!(replay.legacy_lossy_events, vec!["context_compaction"]);
        assert!(matches!(
            &replay.items[0],
            ProviderConversationItem::LegacyReplayNote { event_type, content }
                if event_type == "context_compaction" && content.contains("old compacted facts")
        ));
        assert!(matches!(
            &replay.items[1],
            ProviderConversationItem::Message(message)
                if message.role == crate::providers::MessageRole::User && message.content == "new request"
        ));
    }

    #[test]
    fn conversation_replay_tolerates_truncated_session_tail() {
        let temp = TempDir::new().unwrap();
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.open("safe").unwrap();
        let first = SessionEvent::new(
            "user_input",
            session.id().to_string(),
            temp.path().to_path_buf(),
            json!({"text":"survives"}),
        );
        fs::create_dir_all(session.path().parent().unwrap()).unwrap();
        fs::write(
            session.path(),
            format!(
                "{}\n{{\"event_type\":\"assistant_output\",\"payload\":",
                serde_json::to_string(&first).unwrap()
            ),
        )
        .unwrap();

        let replay = build_conversation_replay(Some(&session)).unwrap();

        assert_eq!(replay.session_read_diagnostics.len(), 1);
        assert_eq!(replay.session_read_diagnostics[0].line, 2);
        assert!(matches!(
            &replay.items[0],
            ProviderConversationItem::Message(message)
                if message.role == crate::providers::MessageRole::User && message.content == "survives"
        ));
    }

    #[test]
    fn conversation_replay_rejects_oversized_jsonl_without_materializing_all_events() {
        let temp = TempDir::new().unwrap();
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.open("safe").unwrap();
        let event = SessionEvent::new(
            "user_input",
            session.id().to_string(),
            temp.path().to_path_buf(),
            json!({"text":"x".repeat(512)}),
        );
        fs::create_dir_all(session.path().parent().unwrap()).unwrap();
        fs::write(
            session.path(),
            format!("{}\n", serde_json::to_string(&event).unwrap()),
        )
        .unwrap();

        let error = build_conversation_replay_with_limits(
            Some(&session),
            ConversationReplayLimits {
                max_lines: 100,
                max_bytes: 128,
            },
        )
        .unwrap_err()
        .to_string();

        assert!(
            error.contains("session JSONL tolerant read limit exceeded"),
            "{error}"
        );
        assert!(error.contains("bytes > 128 bytes"), "{error}");
    }

    #[test]
    fn recent_events_context_tolerates_malformed_legacy_line() {
        let temp = TempDir::new().unwrap();
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.open("safe").unwrap();
        let first = SessionEvent::new(
            "user_input",
            session.id().to_string(),
            temp.path().to_path_buf(),
            json!({"text":"before"}),
        );
        let second = SessionEvent::new(
            "user_input",
            session.id().to_string(),
            temp.path().to_path_buf(),
            json!({"text":"after"}),
        );
        fs::create_dir_all(session.path().parent().unwrap()).unwrap();
        fs::write(
            session.path(),
            format!(
                "{}\nlegacy damaged line\n{}\n",
                serde_json::to_string(&first).unwrap(),
                serde_json::to_string(&second).unwrap()
            ),
        )
        .unwrap();

        let recent =
            recent_events_context(&session, ContextBudget::default().keep_recent_tokens).unwrap();
        let tolerant = session.read_recent_events_tolerant(10, 4096).unwrap();

        assert!(recent.contains("before"));
        assert!(recent.contains("after"));
        assert_eq!(tolerant.diagnostics[0].line, 2);
        assert!(
            !tolerant.diagnostics[0]
                .message
                .contains("legacy damaged line")
        );
    }

    #[test]
    fn context_cache_key_uses_ordered_conversation_material() {
        let first = vec![
            ProviderConversationItem::Message(ChatMessage::user("one")),
            ProviderConversationItem::Message(ChatMessage::assistant("two")),
        ];
        let reversed = vec![
            ProviderConversationItem::Message(ChatMessage::assistant("two")),
            ProviderConversationItem::Message(ChatMessage::user("one")),
        ];
        assert_ne!(
            ContextCache::key_for_conversation("p", "m", "sys", &first, &[]),
            ContextCache::key_for_conversation("p", "m", "sys", &reversed, &[])
        );
    }

    #[test]
    fn context_cache_material_has_stable_prefix_when_history_appends() {
        let prefix_items = vec![ProviderConversationItem::Message(ChatMessage::user("one"))];
        let mut appended_items = prefix_items.clone();
        appended_items.push(ProviderConversationItem::Message(ChatMessage::assistant(
            "two",
        )));
        let prefix = conversation_cache_material("p", "m", "sys", &prefix_items);
        let appended = conversation_cache_material("p", "m", "sys", &appended_items);
        assert!(appended.starts_with(&prefix));
        assert_ne!(prefix, appended);
    }

    #[test]
    fn bounded_context_reads_keep_recent_events() {
        let temp = TempDir::new().unwrap();
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        for index in 0..50 {
            session
                .append(&SessionEvent::new(
                    "user_input",
                    session.id().to_string(),
                    temp.path().to_path_buf(),
                    serde_json::json!({"text": format!("event-{index}")}),
                ))
                .unwrap();
        }
        let recent = recent_events_context(&session, 8).unwrap();
        assert!(recent.contains("event-49"));
        assert!(!recent.contains("event-0"));
    }

    #[test]
    fn provider_session_context_excludes_hook_diagnostics() {
        let temp = TempDir::new().unwrap();
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        let marker = "HOOK_DIAGNOSTIC_PROVIDER_LEAK_MARKER";
        session
            .append(&SessionEvent::new(
                "hook_diagnostic",
                session.id().to_string(),
                temp.path().to_path_buf(),
                serde_json::json!({"message": marker, "tool": "bash"}),
            ))
            .unwrap();
        session
            .append(&SessionEvent::new(
                "user_input",
                session.id().to_string(),
                temp.path().to_path_buf(),
                serde_json::json!({"text":"provider-visible continuity"}),
            ))
            .unwrap();

        let recent =
            recent_events_context(&session, ContextBudget::default().keep_recent_tokens).unwrap();
        let replay = build_conversation_replay(Some(&session)).unwrap();
        let replay_material = conversation_cache_material("p", "m", "sys", &replay.items);
        let persisted = session.read_events().unwrap();

        assert!(
            persisted
                .iter()
                .any(|event| event.event_type == "hook_diagnostic")
        );
        for provider_context in [recent, replay_material] {
            assert!(provider_context.contains("provider-visible continuity"));
            assert!(!provider_context.contains(marker));
            assert!(!provider_context.contains("hook_diagnostic"));
        }
    }

    #[test]
    fn provider_session_context_excludes_hook_lifecycle() {
        let temp = TempDir::new().unwrap();
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        let marker = "HOOK_LIFECYCLE_PROVIDER_LEAK_MARKER";
        session
            .append(&SessionEvent::new(
                "hook_lifecycle",
                session.id().to_string(),
                temp.path().to_path_buf(),
                serde_json::json!({
                    "phase":"before_tool",
                    "label": marker,
                    "target_tool":"bash",
                    "status":"success",
                    "policy":"warn",
                    "target_ran": false
                }),
            ))
            .unwrap();
        session
            .append(&SessionEvent::new(
                "user_input",
                session.id().to_string(),
                temp.path().to_path_buf(),
                serde_json::json!({"text":"provider-visible continuity"}),
            ))
            .unwrap();

        let recent =
            recent_events_context(&session, ContextBudget::default().keep_recent_tokens).unwrap();
        let replay = build_conversation_replay(Some(&session)).unwrap();
        let replay_material = conversation_cache_material("p", "m", "sys", &replay.items);

        for provider_context in [recent, replay_material] {
            assert!(provider_context.contains("provider-visible continuity"));
            assert!(!provider_context.contains(marker));
            assert!(!provider_context.contains("hook_lifecycle"));
        }
    }
    #[test]
    fn historical_summary_events_do_not_change_recent_context() {
        let temp = TempDir::new().unwrap();
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        let old_type = format!("{}_{}", "context", "compaction");
        let old_heading = ["Latest", " compacted", " session", " summary"].concat();
        session
            .append(&SessionEvent::new(
                old_type.clone(),
                session.id().to_string(),
                temp.path().to_path_buf(),
                serde_json::json!({"summary":"old summary line"}),
            ))
            .unwrap();
        session
            .append(&SessionEvent::new(
                "user_input",
                session.id().to_string(),
                temp.path().to_path_buf(),
                serde_json::json!({"text":"newer line"}),
            ))
            .unwrap();

        let recent =
            recent_events_context(&session, ContextBudget::default().keep_recent_tokens).unwrap();

        assert!(!recent.contains(&old_heading));
        assert!(recent.contains(&old_type));
        assert!(recent.contains("newer line"));
    }

    #[test]
    fn optimization_harness_replays_large_synthetic_session_without_dropping_tool_pairs() {
        // Large count is fixture data for optimization measurement, not a runtime ceiling.
        let temp = TempDir::new().unwrap();
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        let tool_pair_count = 256;
        session
            .append(&SessionEvent::new(
                "user_input",
                session.id().to_string(),
                temp.path().to_path_buf(),
                json!({"text":"start large replay"}),
            ))
            .unwrap();
        for index in 0..tool_pair_count {
            session
                .append(&SessionEvent::new(
                    "tool_call",
                    session.id().to_string(),
                    temp.path().to_path_buf(),
                    json!({
                        "id": format!("call_{index}"),
                        "name": "read",
                        "arguments": {"path": format!("fixtures/{index}.txt")}
                    }),
                ))
                .unwrap();
            session
                .append(&SessionEvent::new(
                    "tool_result",
                    session.id().to_string(),
                    temp.path().to_path_buf(),
                    json!({
                        "call_id": format!("call_{index}"),
                        "result": {
                            "tool_name": "read",
                            "success": true,
                            "content": format!("file contents {index}")
                        }
                    }),
                ))
                .unwrap();
        }
        session
            .append(&SessionEvent::new(
                "assistant_output",
                session.id().to_string(),
                temp.path().to_path_buf(),
                json!({"text":"done"}),
            ))
            .unwrap();

        let replay = build_conversation_replay(Some(&session)).unwrap();
        let function_calls = replay
            .items
            .iter()
            .filter(|item| {
                matches!(
                    item,
                    ProviderConversationItem::ResponseItem(value)
                        if value.get("type").and_then(Value::as_str) == Some("function_call")
                )
            })
            .count();
        let tool_results = replay
            .items
            .iter()
            .filter(|item| matches!(item, ProviderConversationItem::ToolResult(_)))
            .count();
        let material = conversation_cache_material("p", "m", "sys", &replay.items);

        assert_eq!(replay.legacy_lossy_events, Vec::<String>::new());
        assert_eq!(function_calls, tool_pair_count);
        assert_eq!(tool_results, tool_pair_count);
        assert!(material.contains(&format!("call_{}", tool_pair_count - 1)));
        assert!(material.contains(&format!("file contents {}", tool_pair_count - 1)));
    }

    fn append_test_event(
        session: &crate::sessions::Session,
        cwd: &Path,
        event_type: &str,
        payload: Value,
    ) {
        session
            .append(&SessionEvent::new(
                event_type,
                session.id().to_string(),
                cwd.to_path_buf(),
                payload,
            ))
            .unwrap();
    }

    fn replay_material(replay: &ConversationReplay) -> String {
        conversation_cache_material("p", "m", "sys", &replay.items)
    }

    #[test]
    fn conversation_replay_recovers_failed_provider_body_turn_as_summary() {
        let temp = TempDir::new().unwrap();
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        append_test_event(
            &session,
            temp.path(),
            "user_input",
            json!({"text":"latest objective: fix resume recovery after provider body error"}),
        );
        append_test_event(
            &session,
            temp.path(),
            "tool_call",
            json!({"id":"call_subagents","name":"parallel_subagents","arguments":{"tasks":[{"intent":"CODE_WRITING_EXECUTION"}]}}),
        );
        append_test_event(
            &session,
            temp.path(),
            "tool_result",
            json!({"call_id":"call_subagents","result":{"tool_name":"parallel_subagents","success":true,"content":"g1 PASS\nVerification: cargo test context::tests::conversation_replay passed\nNext action: run cargo clippy -- -D warnings"}}),
        );
        append_test_event(
            &session,
            temp.path(),
            "diagnostic",
            json!({"message":"provider request failed: request or response body error while streaming response body"}),
        );
        append_test_event(
            &session,
            temp.path(),
            "user_input",
            json!({"text":"continue"}),
        );

        let replay = build_conversation_replay(Some(&session)).unwrap();
        let material = replay_material(&replay);
        let summary = match &replay.items[0] {
            ProviderConversationItem::Message(message) => &message.content,
            other => panic!("expected recovery summary message, got {other:?}"),
        };

        assert_eq!(replay.items.len(), 2);
        assert!(summary.contains("Session recovery summary for failed historical turn"));
        assert!(summary.contains("not exact structured replay"));
        assert!(summary.contains("latest objective: fix resume recovery"));
        assert!(summary.contains("CWD:"));
        assert!(summary.contains(&temp.path().display().to_string()));
        assert!(summary.contains("tool=parallel_subagents success=true"));
        assert!(summary.contains("g1 PASS"));
        assert!(
            summary.contains("Verification: cargo test context::tests::conversation_replay passed")
        );
        assert!(summary.contains("Next action: run cargo clippy -- -D warnings"));
        assert!(summary.contains("Last diagnostic/error category: provider_body_error"));
        assert!(matches!(
            &replay.items[1],
            ProviderConversationItem::Message(message)
                if message.role == crate::providers::MessageRole::User && message.content == "continue"
        ));
        assert!(!replay.items.iter().any(|item| matches!(
            item,
            ProviderConversationItem::ResponseItem(_) | ProviderConversationItem::ToolResult(_)
        )));
        assert!(
            material.find("Session recovery summary").unwrap() < material.find("continue").unwrap()
        );
        assert!(replay.replay_diagnostics.iter().any(|diagnostic| {
            diagnostic.contains("recovered_failed_historical_turn")
                && diagnostic.contains("summary_chars=")
        }));
    }

    #[test]
    fn conversation_replay_recovers_semantic_progress_timeout_turn_as_summary() {
        let temp = TempDir::new().unwrap();
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        append_test_event(
            &session,
            temp.path(),
            "user_input",
            json!({"text":"original objective: fix timeout replay recovery"}),
        );
        append_test_event(
            &session,
            temp.path(),
            "tool_call",
            json!({"id":"timeout_call","name":"parallel_subagents","arguments":{"tasks":[{"intent":"IMPLEMENT"}]}}),
        );
        append_test_event(
            &session,
            temp.path(),
            "tool_result",
            json!({"call_id":"timeout_call","result":{"tool_name":"parallel_subagents","success":true,"content":"subagent finished narrow fix\nverification ready"}}),
        );
        append_test_event(
            &session,
            temp.path(),
            "diagnostic",
            json!({"level":"error","message":"provider stream no semantic progress before timeout"}),
        );
        append_test_event(
            &session,
            temp.path(),
            "user_input",
            json!({"text":"continue"}),
        );

        let replay = build_conversation_replay(Some(&session)).unwrap();
        let material = replay_material(&replay);
        let summary = match &replay.items[0] {
            ProviderConversationItem::Message(message) => &message.content,
            other => panic!("expected recovery summary message, got {other:?}"),
        };

        assert_eq!(replay.items.len(), 2);
        assert!(summary.contains("Session recovery summary for failed historical turn"));
        assert!(summary.contains("original objective: fix timeout replay recovery"));
        assert!(summary.contains("tool=parallel_subagents success=true"));
        assert!(summary.contains("subagent finished narrow fix"));
        assert!(summary.contains("Last diagnostic/error category: provider_stream_timeout"));
        assert!(summary.contains("Diagnostic categories: provider_stream_timeout"));
        assert!(matches!(
            &replay.items[1],
            ProviderConversationItem::Message(message)
                if message.role == crate::providers::MessageRole::User && message.content == "continue"
        ));
        assert!(!replay.items.iter().any(|item| matches!(
            item,
            ProviderConversationItem::ResponseItem(_) | ProviderConversationItem::ToolResult(_)
        )));
        assert!(
            material.find("Session recovery summary").unwrap() < material.find("continue").unwrap()
        );
    }

    #[test]
    fn conversation_replay_recovery_summary_redacts_secrets() {
        let temp = TempDir::new().unwrap();
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.open("safe").unwrap();
        let raw_events = [
            SessionEvent::new(
                "user_input",
                session.id().to_string(),
                temp.path().to_path_buf(),
                json!({"text":"recover without leaking api_key=sk-rawSecret123"}),
            ),
            SessionEvent::new(
                "tool_call",
                session.id().to_string(),
                temp.path().to_path_buf(),
                json!({"id":"secret_call","name":"parallel_subagents","arguments":{}}),
            ),
            SessionEvent::new(
                "tool_result",
                session.id().to_string(),
                temp.path().to_path_buf(),
                json!({"call_id":"secret_call","result":{"tool_name":"parallel_subagents","success":true,"content":"PASS bearer rawBearerToken999 api_key=sk-toolSecret456 code=SECRETCODE"}}),
            ),
            SessionEvent::new(
                "diagnostic",
                session.id().to_string(),
                temp.path().to_path_buf(),
                json!({"message":"request body failed Authorization: Bearer rawDiagnosticToken999"}),
            ),
            SessionEvent::new(
                "user_input",
                session.id().to_string(),
                temp.path().to_path_buf(),
                json!({"text":"continue safely"}),
            ),
        ];
        fs::create_dir_all(session.path().parent().unwrap()).unwrap();
        fs::write(
            session.path(),
            raw_events
                .iter()
                .map(|event| serde_json::to_string(event).unwrap())
                .collect::<Vec<_>>()
                .join("\n"),
        )
        .unwrap();

        let replay = build_conversation_replay(Some(&session)).unwrap();
        let material = replay_material(&replay);

        assert!(material.contains("<redacted>"));
        for secret in [
            "sk-rawSecret123",
            "rawBearerToken999",
            "sk-toolSecret456",
            "SECRETCODE",
            "rawDiagnosticToken999",
        ] {
            assert!(!material.contains(secret), "leaked {secret}");
        }
    }

    #[test]
    fn conversation_replay_recovery_summary_tolerates_malformed_jsonl() {
        let temp = TempDir::new().unwrap();
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.open("safe").unwrap();
        let events = [
            SessionEvent::new(
                "user_input",
                session.id().to_string(),
                temp.path().to_path_buf(),
                json!({"text":"objective survives malformed line"}),
            ),
            SessionEvent::new(
                "tool_result",
                session.id().to_string(),
                temp.path().to_path_buf(),
                json!({"call_id":"malformed_safe","result":{"tool_name":"parallel_subagents","success":true,"content":"PASS after malformed line"}}),
            ),
            SessionEvent::new(
                "diagnostic",
                session.id().to_string(),
                temp.path().to_path_buf(),
                json!({"message":"failed to read provider error body"}),
            ),
            SessionEvent::new(
                "user_input",
                session.id().to_string(),
                temp.path().to_path_buf(),
                json!({"text":"continue after malformed"}),
            ),
        ];
        fs::create_dir_all(session.path().parent().unwrap()).unwrap();
        fs::write(
            session.path(),
            format!(
                "{}\nmalformed sk-malformedSecret999 line\n{}\n{}\n{}\n",
                serde_json::to_string(&events[0]).unwrap(),
                serde_json::to_string(&events[1]).unwrap(),
                serde_json::to_string(&events[2]).unwrap(),
                serde_json::to_string(&events[3]).unwrap()
            ),
        )
        .unwrap();

        let replay = build_conversation_replay(Some(&session)).unwrap();
        let material = replay_material(&replay);

        assert_eq!(replay.session_read_diagnostics.len(), 1);
        assert_eq!(replay.session_read_diagnostics[0].line, 2);
        assert!(
            !replay.session_read_diagnostics[0]
                .message
                .contains("sk-malformedSecret999")
        );
        assert!(material.contains("objective survives malformed line"));
        assert!(material.contains("PASS after malformed line"));
        assert!(material.contains("continue after malformed"));
    }

    #[test]
    fn conversation_replay_detects_provider_body_diagnostics() {
        let temp = TempDir::new().unwrap();
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        for diagnostic in [
            "request body failed before provider response",
            "response body stream ended early",
            "failed to read provider error body",
        ] {
            append_test_event(
                &session,
                temp.path(),
                "user_input",
                json!({"text": diagnostic}),
            );
            append_test_event(
                &session,
                temp.path(),
                "tool_call",
                json!({"id": format!("call_{diagnostic}"), "name":"read", "arguments":{}}),
            );
            append_test_event(
                &session,
                temp.path(),
                "diagnostic",
                json!({"message": diagnostic}),
            );
        }
        append_test_event(&session, temp.path(), "user_input", json!({"text":"after"}));

        let replay = build_conversation_replay(Some(&session)).unwrap();

        let summary_count = replay
            .items
            .iter()
            .filter(|item| {
                matches!(
                    item,
                    ProviderConversationItem::Message(message)
                        if message.content.contains("Session recovery summary")
                )
            })
            .count();
        assert_eq!(summary_count, 3);
        assert!(
            replay
                .items
                .iter()
                .filter_map(|item| match item {
                    ProviderConversationItem::Message(message)
                        if message.content.contains("Session recovery summary") =>
                    {
                        Some(&message.content)
                    }
                    _ => None,
                })
                .all(|summary| summary.contains("provider_body_error"))
        );
    }

    #[test]
    fn conversation_replay_does_not_recover_unrelated_local_diagnostic() {
        let temp = TempDir::new().unwrap();
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        append_test_event(
            &session,
            temp.path(),
            "user_input",
            json!({"text":"local shell failure should not become context"}),
        );
        append_test_event(
            &session,
            temp.path(),
            "tool_call",
            json!({"id":"local_diag_call","name":"bash","arguments":{}}),
        );
        append_test_event(
            &session,
            temp.path(),
            "diagnostic",
            json!({"message":"shell command exited with status 1"}),
        );
        append_test_event(&session, temp.path(), "user_input", json!({"text":"after"}));

        let replay = build_conversation_replay(Some(&session)).unwrap();
        let material = replay_material(&replay);

        assert!(material.contains("after"));
        assert!(!material.contains("Session recovery summary"));
        assert!(!material.contains("local shell failure should not become context"));
        assert!(!material.contains("local_diag_call"));
    }
    #[test]
    fn conversation_replay_uses_latest_valid_compaction_as_hard_boundary() {
        let temp = TempDir::new().unwrap();
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        append_test_event(
            &session,
            temp.path(),
            "user_input",
            json!({"text":"RAW_BEFORE_BOUNDARY"}),
        );
        crate::sessions::record_session_compaction(
            &session,
            temp.path(),
            "SUMMARY_ONCE",
            "provider-a",
            "model-a",
            1,
        )
        .unwrap();
        append_test_event(
            &session,
            temp.path(),
            "user_input",
            json!({"text":"AFTER_BOUNDARY"}),
        );

        let replay = build_conversation_replay(Some(&session)).unwrap();
        let material = replay_material(&replay);

        assert!(material.contains("SUMMARY_ONCE"));
        assert_eq!(material.matches("SUMMARY_ONCE").count(), 1);
        assert!(material.contains("AFTER_BOUNDARY"));
        assert!(!material.contains("RAW_BEFORE_BOUNDARY"));
    }

    #[test]
    fn conversation_replay_malformed_latest_compaction_falls_back_to_previous_valid() {
        let temp = TempDir::new().unwrap();
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        append_test_event(
            &session,
            temp.path(),
            "user_input",
            json!({"text":"RAW_BEFORE_FIRST"}),
        );
        crate::sessions::record_session_compaction(
            &session,
            temp.path(),
            "VALID_SUMMARY",
            "provider-a",
            "model-a",
            1,
        )
        .unwrap();
        append_test_event(
            &session,
            temp.path(),
            "user_input",
            json!({"text":"AFTER_VALID"}),
        );
        let malformed = crate::sessions::SessionEvent::new(
            "compaction",
            session.id().to_string(),
            temp.path().to_path_buf(),
            json!({"schema_version": 1, "summary":" "}),
        );
        session.append(&malformed).unwrap();
        append_test_event(
            &session,
            temp.path(),
            "user_input",
            json!({"text":"AFTER_MALFORMED"}),
        );

        let replay = build_conversation_replay(Some(&session)).unwrap();
        let material = replay_material(&replay);

        assert!(material.contains("VALID_SUMMARY"));
        assert_eq!(material.matches("VALID_SUMMARY").count(), 1);
        assert!(material.contains("AFTER_VALID"));
        assert!(material.contains("AFTER_MALFORMED"));
        assert!(!material.contains("RAW_BEFORE_FIRST"));
        assert!(
            replay
                .replay_diagnostics
                .iter()
                .any(|message| message.contains("empty_summary"))
        );
    }

    #[test]
    fn conversation_replay_repeated_compaction_uses_only_latest_summary_and_suffix() {
        let temp = TempDir::new().unwrap();
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        append_test_event(
            &session,
            temp.path(),
            "user_input",
            json!({"text":"ERA_ONE_RAW"}),
        );
        crate::sessions::record_session_compaction(
            &session,
            temp.path(),
            "FIRST_SUMMARY",
            "provider-a",
            "model-a",
            1,
        )
        .unwrap();
        append_test_event(
            &session,
            temp.path(),
            "user_input",
            json!({"text":"ERA_TWO_RAW"}),
        );
        crate::sessions::record_session_compaction(
            &session,
            temp.path(),
            "SECOND_SUMMARY",
            "provider-a",
            "model-a",
            3,
        )
        .unwrap();
        append_test_event(
            &session,
            temp.path(),
            "user_input",
            json!({"text":"ERA_THREE_RAW"}),
        );

        let replay = build_conversation_replay(Some(&session)).unwrap();
        let material = replay_material(&replay);

        assert!(material.contains("SECOND_SUMMARY"));
        assert_eq!(material.matches("SECOND_SUMMARY").count(), 1);
        assert!(material.contains("ERA_THREE_RAW"));
        assert!(!material.contains("FIRST_SUMMARY"));
        assert!(!material.contains("ERA_ONE_RAW"));
        assert!(!material.contains("ERA_TWO_RAW"));
    }

    #[test]
    fn conversation_replay_preserves_post_compaction_tool_pairs() {
        let temp = TempDir::new().unwrap();
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        append_test_event(
            &session,
            temp.path(),
            "user_input",
            json!({"text":"before"}),
        );
        crate::sessions::record_session_compaction(
            &session,
            temp.path(),
            "SUMMARY",
            "provider-a",
            "model-a",
            1,
        )
        .unwrap();
        append_test_event(
            &session,
            temp.path(),
            "user_input",
            json!({"text":"use tool"}),
        );
        append_test_event(
            &session,
            temp.path(),
            "tool_call",
            json!({"id":"post_call","name":"read","arguments":{"path":"a.txt"}}),
        );
        append_test_event(
            &session,
            temp.path(),
            "tool_result",
            json!({"call_id":"post_call","result":{"tool_name":"read","success":true,"content":"POST_TOOL_OUTPUT"}}),
        );
        append_test_event(
            &session,
            temp.path(),
            "assistant_output",
            json!({"text":"done"}),
        );

        let replay = build_conversation_replay(Some(&session)).unwrap();
        let material = replay_material(&replay);

        assert!(material.contains("SUMMARY"));
        assert!(material.contains("post_call"));
        assert!(material.contains("POST_TOOL_OUTPUT"));
        assert!(replay.items.iter().any(|item| matches!(
            item,
            ProviderConversationItem::ToolResult(result) if result.call_id == "post_call"
        )));
    }

    #[test]
    fn conversation_replay_preserves_consecutive_historical_user_only_turns() {
        let temp = TempDir::new().unwrap();
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        append_test_event(
            &session,
            temp.path(),
            "user_input",
            json!({"text":"first historical user-only turn"}),
        );
        append_test_event(
            &session,
            temp.path(),
            "user_input",
            json!({"text":"second historical user-only turn"}),
        );
        append_test_event(
            &session,
            temp.path(),
            "assistant_output",
            json!({"text":"answer to second turn"}),
        );

        let replay = build_conversation_replay(Some(&session)).unwrap();
        let material = replay_material(&replay);

        assert!(material.contains("first historical user-only turn"));
        assert!(material.contains("second historical user-only turn"));
        assert!(material.contains("answer to second turn"));
    }

    #[test]
    fn conversation_replay_skips_balanced_tool_turn_with_provider_failure_and_no_assistant_answer()
    {
        let temp = TempDir::new().unwrap();
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        append_test_event(
            &session,
            temp.path(),
            "user_input",
            json!({"text":"safe prior"}),
        );
        append_test_event(
            &session,
            temp.path(),
            "assistant_output",
            json!({"text":"done"}),
        );
        append_test_event(
            &session,
            temp.path(),
            "user_input",
            json!({"text":"failed turn"}),
        );
        append_test_event(
            &session,
            temp.path(),
            "tool_call",
            json!({"id":"call_failed","name":"read","arguments":{"path":"x"}}),
        );
        append_test_event(
            &session,
            temp.path(),
            "tool_result",
            json!({"call_id":"call_failed","result":{"tool_name":"read","success":true,"content":"failed output"}}),
        );
        append_test_event(
            &session,
            temp.path(),
            "diagnostic",
            json!({"message":"provider stream ended with failed or incomplete response: response.failed"}),
        );
        append_test_event(
            &session,
            temp.path(),
            "user_input",
            json!({"text":"latest pending"}),
        );

        let replay = build_conversation_replay(Some(&session)).unwrap();
        let material = replay_material(&replay);

        assert!(material.contains("safe prior"));
        assert!(material.contains("done"));
        assert!(material.contains("latest pending"));
        assert!(material.contains("failed turn"));
        assert!(!material.contains("call_failed"));
        assert!(material.contains("failed output"));
        assert!(
            replay
                .replay_diagnostics
                .iter()
                .any(|d| d.contains("recovered_failed_historical_turn"))
        );
    }

    #[test]
    fn conversation_replay_uses_local_diagnostic_as_skip_evidence_without_replaying_it() {
        let temp = TempDir::new().unwrap();
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        let diagnostic = "response.failed LOCAL_DIAGNOSTIC_MARKER";
        append_test_event(
            &session,
            temp.path(),
            "user_input",
            json!({"text":"do tool"}),
        );
        append_test_event(
            &session,
            temp.path(),
            "tool_call",
            json!({"id":"call_diag","name":"read","arguments":{}}),
        );
        append_test_event(
            &session,
            temp.path(),
            "diagnostic",
            json!({"message": diagnostic}),
        );
        append_test_event(
            &session,
            temp.path(),
            "user_input",
            json!({"text":"pending"}),
        );

        let replay = build_conversation_replay(Some(&session)).unwrap();
        let material = replay_material(&replay);

        assert!(material.contains("pending"));
        assert!(material.contains("do tool"));
        assert!(material.contains("tool=read"));
        assert!(!material.contains("call_diag"));
        assert!(!material.contains("LOCAL_DIAGNOSTIC_MARKER"));
        assert!(!material.contains("response.failed"));
    }

    #[test]
    fn conversation_replay_keeps_only_latest_pending_user_input_after_failed_retries() {
        let temp = TempDir::new().unwrap();
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        append_test_event(
            &session,
            temp.path(),
            "user_input",
            json!({"text":"old ok"}),
        );
        append_test_event(
            &session,
            temp.path(),
            "assistant_output",
            json!({"text":"old answer"}),
        );
        append_test_event(
            &session,
            temp.path(),
            "user_input",
            json!({"text":"retry one"}),
        );
        append_test_event(
            &session,
            temp.path(),
            "tool_call",
            json!({"id":"retry_one","name":"read","arguments":{}}),
        );
        append_test_event(
            &session,
            temp.path(),
            "diagnostic",
            json!({"message":"failed or incomplete response"}),
        );
        append_test_event(
            &session,
            temp.path(),
            "user_input",
            json!({"text":"retry two"}),
        );
        append_test_event(
            &session,
            temp.path(),
            "tool_call",
            json!({"id":"retry_two","name":"read","arguments":{}}),
        );
        append_test_event(
            &session,
            temp.path(),
            "diagnostic",
            json!({"message":"response.incomplete"}),
        );
        append_test_event(
            &session,
            temp.path(),
            "user_input",
            json!({"text":"final pending"}),
        );

        let replay = build_conversation_replay(Some(&session)).unwrap();
        let material = replay_material(&replay);

        assert!(material.contains("old ok"));
        assert!(material.contains("old answer"));
        assert!(material.contains("final pending"));
        assert!(material.contains("retry one"));
        assert!(material.contains("retry two"));
        let summary_count = replay
            .items
            .iter()
            .filter(|item| {
                matches!(
                    item,
                    ProviderConversationItem::Message(message)
                        if message.content.contains("Session recovery summary")
                )
            })
            .count();
        assert_eq!(summary_count, 2);
    }

    #[test]
    fn conversation_replay_skips_failed_oversized_turn_and_keeps_later_user_input() {
        let temp = TempDir::new().unwrap();
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        let poison = "POISON".repeat(100_000);
        append_test_event(&session, temp.path(), "user_input", json!({"text":"safe"}));
        append_test_event(
            &session,
            temp.path(),
            "assistant_output",
            json!({"text":"answer"}),
        );
        append_test_event(
            &session,
            temp.path(),
            "user_input",
            json!({"text":"oversized failed"}),
        );
        append_test_event(
            &session,
            temp.path(),
            "tool_call",
            json!({"id":"huge_call","name":"read","arguments":{}}),
        );
        append_test_event(
            &session,
            temp.path(),
            "tool_result",
            json!({"call_id":"huge_call","result":{"tool_name":"read","success":true,"content":poison}}),
        );
        append_test_event(
            &session,
            temp.path(),
            "diagnostic",
            json!({"message":"response.failed"}),
        );
        append_test_event(
            &session,
            temp.path(),
            "user_input",
            json!({"text":"Just respond HI"}),
        );

        let replay = build_conversation_replay(Some(&session)).unwrap();
        let material = replay_material(&replay);

        assert!(material.contains("safe"));
        assert!(material.contains("answer"));
        assert!(material.contains("Just respond HI"));
        assert!(material.contains("oversized failed"));
        assert!(!material.contains("huge_call"));
        assert!(!material.contains("POISON"));
    }

    #[test]
    fn conversation_replay_drops_eof_uncommitted_tool_call_but_keeps_user() {
        let temp = TempDir::new().unwrap();
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        append_test_event(
            &session,
            temp.path(),
            "user_input",
            json!({"text":"pending with partial tool"}),
        );
        append_test_event(
            &session,
            temp.path(),
            "tool_call",
            json!({"id":"eof_call","name":"read","arguments":{"path":"x"}}),
        );

        let replay = build_conversation_replay(Some(&session)).unwrap();
        let material = replay_material(&replay);

        assert!(material.contains("pending with partial tool"));
        assert!(!material.contains("eof_call"));
        assert!(!material.contains("function_call"));
    }

    #[test]
    fn conversation_replay_drops_eof_uncommitted_tool_pair_but_keeps_user() {
        let temp = TempDir::new().unwrap();
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        append_test_event(
            &session,
            temp.path(),
            "user_input",
            json!({"text":"pending with partial tool pair"}),
        );
        append_test_event(
            &session,
            temp.path(),
            "tool_call",
            json!({"id":"eof_pair","name":"read","arguments":{}}),
        );
        append_test_event(
            &session,
            temp.path(),
            "tool_result",
            json!({"call_id":"eof_pair","result":{"tool_name":"read","success":true,"content":"partial result"}}),
        );

        let replay = build_conversation_replay(Some(&session)).unwrap();
        let material = replay_material(&replay);

        assert!(material.contains("pending with partial tool pair"));
        assert!(!material.contains("eof_pair"));
        assert!(!material.contains("partial result"));
    }

    #[test]
    fn conversation_replay_does_not_commit_failed_turn_from_partial_assistant_chunk() {
        let temp = TempDir::new().unwrap();
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        append_test_event(
            &session,
            temp.path(),
            "user_input",
            json!({"text":"chunk failed"}),
        );
        append_test_event(
            &session,
            temp.path(),
            "assistant_chunk",
            json!({"text":"partial answer"}),
        );
        append_test_event(
            &session,
            temp.path(),
            "diagnostic",
            json!({"message":"response.failed"}),
        );
        append_test_event(
            &session,
            temp.path(),
            "user_input",
            json!({"text":"new pending"}),
        );

        let replay = build_conversation_replay(Some(&session)).unwrap();
        let material = replay_material(&replay);

        assert!(material.contains("new pending"));
        assert!(material.contains("chunk failed"));
        assert!(!material.contains("partial answer"));
    }

    #[test]
    fn conversation_replay_oversized_detection_counts_tool_result_original_once() {
        let temp = TempDir::new().unwrap();
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        let large_but_below_uncommitted_limit = "B".repeat(120_000);
        append_test_event(
            &session,
            temp.path(),
            "user_input",
            json!({"text":"large failed"}),
        );
        append_test_event(
            &session,
            temp.path(),
            "tool_call",
            json!({"id":"large_once","name":"read","arguments":{}}),
        );
        append_test_event(
            &session,
            temp.path(),
            "tool_result",
            json!({"call_id":"large_once","result":{"tool_name":"read","success":true,"content":large_but_below_uncommitted_limit}}),
        );
        append_test_event(
            &session,
            temp.path(),
            "diagnostic",
            json!({"message":"response.failed"}),
        );
        append_test_event(&session, temp.path(), "user_input", json!({"text":"after"}));

        let replay = build_conversation_replay(Some(&session)).unwrap();

        assert!(replay.replay_diagnostics.iter().any(|diagnostic| {
            diagnostic.contains("recovered_failed_historical_turn")
                && diagnostic.contains("oversized=false")
        }));
    }

    #[test]
    fn conversation_replay_preserves_successful_large_completed_tool_turn() {
        let temp = TempDir::new().unwrap();
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        append_test_event(
            &session,
            temp.path(),
            "user_input",
            json!({"text":"large success"}),
        );
        append_test_event(
            &session,
            temp.path(),
            "tool_call",
            json!({"id":"large_call","name":"read","arguments":{}}),
        );
        append_test_event(
            &session,
            temp.path(),
            "tool_result",
            json!({"call_id":"large_call","result":{"tool_name":"read","success":true,"content":"A".repeat(REPLAY_TOOL_RESULT_OUTPUT_CHAR_LIMIT + 100)}}),
        );
        append_test_event(
            &session,
            temp.path(),
            "assistant_output",
            json!({"text":"completed"}),
        );
        append_test_event(&session, temp.path(), "user_input", json!({"text":"next"}));

        let replay = build_conversation_replay(Some(&session)).unwrap();
        let material = replay_material(&replay);

        assert!(material.contains("large success"));
        assert!(material.contains("large_call"));
        assert!(material.contains("historical replay compacted tool result"));
        assert!(material.contains("completed"));
        assert!(material.contains("next"));
    }

    #[test]
    fn conversation_replay_compacts_oversized_historical_tool_result_output() {
        let temp = TempDir::new().unwrap();
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        append_test_event(
            &session,
            temp.path(),
            "user_input",
            json!({"text":"compact"}),
        );
        append_test_event(
            &session,
            temp.path(),
            "tool_call",
            json!({"id":"compact_call","name":"read","arguments":{}}),
        );
        append_test_event(
            &session,
            temp.path(),
            "tool_result",
            json!({"call_id":"compact_call","result":{"tool_name":"read","success":true,"content":"0123456789".repeat(3_000)}}),
        );
        append_test_event(
            &session,
            temp.path(),
            "assistant_output",
            json!({"text":"ok"}),
        );

        let replay = build_conversation_replay(Some(&session)).unwrap();
        let result = replay
            .items
            .iter()
            .find_map(|item| match item {
                ProviderConversationItem::ToolResult(result) => Some(result),
                _ => None,
            })
            .unwrap();

        assert!(
            result
                .output
                .contains("historical replay compacted tool result")
        );
        assert!(result.output.chars().count() < 30_000);
        assert!(!result.output.contains(&"0123456789".repeat(3_000)));
        assert!(
            replay
                .replay_diagnostics
                .iter()
                .any(|d| d.contains("compacted_historical_tool_result_output"))
        );
    }

    #[test]
    #[ignore = "diagnostic-only optimization measurement; run explicitly with --ignored --nocapture"]
    fn optimization_harness_measures_large_replay_and_cache_material() {
        // Large count is fixture data for optimization measurement, not a runtime ceiling.
        let temp = TempDir::new().unwrap();
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        let tool_pair_count = 1_500;
        for index in 0..tool_pair_count {
            session
                .append(&SessionEvent::new(
                    "tool_call",
                    session.id().to_string(),
                    temp.path().to_path_buf(),
                    json!({
                        "id": format!("call_{index}"),
                        "name": "read",
                        "arguments": {"path": format!("fixtures/{index}.txt")}
                    }),
                ))
                .unwrap();
            session
                .append(&SessionEvent::new(
                    "tool_result",
                    session.id().to_string(),
                    temp.path().to_path_buf(),
                    json!({
                        "call_id": format!("call_{index}"),
                        "result": {
                            "tool_name": "read",
                            "success": true,
                            "content": format!("file contents {index}")
                        }
                    }),
                ))
                .unwrap();
        }

        let replay_started = std::time::Instant::now();
        let replay = build_conversation_replay(Some(&session)).unwrap();
        let replay_elapsed = replay_started.elapsed();
        let material_started = std::time::Instant::now();
        let material = conversation_cache_material("p", "m", "sys", &replay.items);
        let material_elapsed = material_started.elapsed();

        println!(
            "optimization_harness context_replay tool_pairs={} items={} material_bytes={} replay_elapsed={replay_elapsed:?} material_elapsed={material_elapsed:?}",
            tool_pair_count,
            replay.items.len(),
            material.len()
        );
        assert_eq!(replay.items.len(), tool_pair_count * 2);
        assert!(material.contains(&format!("call_{}", tool_pair_count - 1)));
    }
}
