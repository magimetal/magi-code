use super::{BASH_MODE_RESPONSE_TITLE, PREVIEW_LINE_MAX_DISPLAY_WIDTH, TOOL_PREVIEW_LINES};
use crate::{
    hash::stable_hash,
    output::{ActivityId, ActivityStatus, redact_sensitive_text, sanitize_display_controls},
    rendering::{DisplayLine, RenderInputKind, render},
    tui::{
        INLINE_SEPARATOR_CHAR, normalize_inline_separators, rsplit_once_inline_separator,
        state::MissionControlState,
        transcript::{self},
    },
};
#[cfg(test)]
use std::cell::Cell;
use std::sync::Arc;
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

#[cfg(test)]
thread_local! {
    static PROJECT_ENTRY_COUNT: Cell<usize> = const { Cell::new(0) };
}

#[cfg(test)]
pub(crate) fn reset_project_entry_count_for_test() {
    PROJECT_ENTRY_COUNT.with(|count| count.set(0));
}

#[cfg(test)]
pub(crate) fn project_entry_count_for_test() -> usize {
    PROJECT_ENTRY_COUNT.with(Cell::get)
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct TranscriptCardId {
    pub(crate) entry_index: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TranscriptCardRole {
    UserPrompt,
    Browser,
    Bash,
    Reasoning,
    Read,
    Grep,
    AstGrep,
    CodeSearch,
    WebSearch,
    Find,
    ListFiles,
    RepoMap,
    Tool,
    Write,
    HashEdit,
    SubagentBatch,
    Assistant,
    ViewImage,
    Session,
    Diagnostic,
    Compaction,
    Error,
    Empty,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TranscriptCardStatus {
    Running,
    Success,
    Failed,
    Canceled,
    None,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TranscriptActivityLink {
    pub(crate) activity_id: ActivityId,
    pub(crate) tool_name: String,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct TranscriptCard {
    pub(crate) id: TranscriptCardId,
    pub(crate) role: TranscriptCardRole,
    pub(crate) status: TranscriptCardStatus,
    pub(crate) title: String,
    pub(crate) metadata: Vec<String>,
    pub(crate) body: String,
    pub(crate) assistant_lines: Vec<DisplayLine>,
    pub(crate) children: Vec<TranscriptCardChild>,
    pub(crate) subagent_card: Option<SubagentCardSummary>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TranscriptCardChild {
    pub(crate) label: String,
    pub(crate) status: TranscriptCardStatus,
    pub(crate) metadata: Vec<String>,
    pub(crate) body: String,
    pub(crate) task_id: String,
    pub(crate) intent: String,
    pub(crate) identity: Option<String>,
    pub(crate) agent: Option<String>,
    pub(crate) model_line: Option<String>,
    pub(crate) live_tail: Vec<String>,
    pub(crate) activity_id: Option<ActivityId>,
    pub(crate) update_sequence: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SubagentCardSummary {
    pub(crate) total: usize,
    pub(crate) done: usize,
    pub(crate) failed: usize,
    pub(crate) running: usize,
    pub(crate) selected_task_id: Option<String>,
    pub(crate) follow_live: bool,
    pub(crate) batch_id: Option<ActivityId>,
}

pub(crate) fn project_cards(state: &MissionControlState) -> Vec<TranscriptCard> {
    if state.transcript.is_empty() {
        return vec![TranscriptCard {
            id: TranscriptCardId { entry_index: 0 },
            role: TranscriptCardRole::Empty,
            status: TranscriptCardStatus::None,
            title: "Transcript".to_string(),
            metadata: Vec::new(),
            body: "Transcript will appear here. Type a prompt below.".to_string(),
            assistant_lines: Vec::new(),
            children: Vec::new(),
            subagent_card: None,
        }];
    }
    project_card_spans(state)
        .map(|span| {
            let mut card = span.card.as_ref().clone();
            card.id.entry_index = span.first_entry_index;
            card
        })
        .collect()
}

pub(crate) struct ProjectedTranscriptCard {
    pub(crate) card: Arc<TranscriptCard>,
    pub(crate) first_entry_index: usize,
    pub(crate) end_entry_index: usize,
    pub(crate) content_marker: u64,
}

fn project_card_span(
    state: &MissionControlState,
    first: usize,
    end: usize,
) -> ProjectedTranscriptCard {
    let mut content_marker = transcript_card_content_marker(state, first, &state.transcript[first]);
    let mut card = cached_project_entry(state, first, &state.transcript[first]);
    if card.role == TranscriptCardRole::Reasoning && end > first + 1 {
        Arc::make_mut(&mut card).body = (first..end)
            .filter_map(|index| state.transcript.get(index))
            .map(|entry| {
                entry
                    .strip_prefix("thinking: ")
                    .unwrap_or(entry)
                    .trim_end_matches('\n')
            })
            .collect::<Vec<_>>()
            .join("\n\n");
        for index in first + 1..end {
            content_marker = hash_combine(content_marker, state.transcript_entry_revision(index));
        }
    }
    content_marker = hash_combine(content_marker, end.saturating_sub(first) as u64);
    ProjectedTranscriptCard {
        card,
        first_entry_index: first,
        end_entry_index: end,
        content_marker,
    }
}

fn next_forward_span(state: &MissionControlState, first: usize) -> usize {
    if !state
        .transcript
        .get(first)
        .is_some_and(|entry| entry.starts_with("thinking: "))
    {
        return first + 1;
    }
    let mut end = first + 1;
    while state
        .transcript
        .get(end)
        .is_some_and(|entry| entry.starts_with("thinking: "))
    {
        end += 1;
    }
    end
}

pub(crate) fn project_card_spans(
    state: &MissionControlState,
) -> impl Iterator<Item = ProjectedTranscriptCard> + '_ {
    let mut index = 0;
    std::iter::from_fn(move || {
        if index >= state.transcript.len() {
            return None;
        }
        let end = next_forward_span(state, index);
        let span = project_card_span(state, index, end);
        index = end;
        Some(span)
    })
}

pub(crate) fn project_card_spans_reverse(
    state: &MissionControlState,
) -> impl Iterator<Item = ProjectedTranscriptCard> + '_ {
    let mut end = state.transcript.len();
    std::iter::from_fn(move || {
        if end == 0 {
            return None;
        }
        let mut first = end - 1;
        while first > 0
            && state
                .transcript
                .get(first - 1)
                .is_some_and(|entry| entry.starts_with("thinking: "))
            && state
                .transcript
                .get(first)
                .is_some_and(|entry| entry.starts_with("thinking: "))
        {
            first -= 1;
        }
        let span = project_card_span(state, first, end);
        end = first;
        Some(span)
    })
}

pub(super) fn cached_project_entry(
    state: &MissionControlState,
    entry_index: usize,
    entry: &str,
) -> Arc<TranscriptCard> {
    let content_marker = transcript_card_content_marker(state, entry_index, entry);
    let cache_index = state
        .transcript_absolute_index(entry_index)
        .unwrap_or(entry_index);
    if let Some(cached) = state.transcript_cache.borrow().cards.get(&cache_index)
        && cached.content_marker == content_marker
    {
        return Arc::clone(&cached.card);
    }

    let card = Arc::new(normalize_projected_card(project_entry(
        state,
        entry_index,
        entry,
    )));
    state.transcript_cache.borrow_mut().cards.insert(
        cache_index,
        transcript::CachedTranscriptCard {
            content_marker,
            card: Arc::clone(&card),
        },
    );
    card
}

#[cfg(test)]
pub(crate) fn cached_card_ptr_for_test(
    state: &MissionControlState,
    entry_index: usize,
) -> *const TranscriptCard {
    Arc::as_ptr(&cached_project_entry(
        state,
        entry_index,
        &state.transcript[entry_index],
    ))
}

pub(super) fn transcript_card_content_marker(
    state: &MissionControlState,
    entry_index: usize,
    _entry: &str,
) -> u64 {
    let mut hash = hash_combine(
        0x6a09_e667_f3bc_c909,
        state.transcript_entry_revision(entry_index),
    );
    if state.active_assistant_transcript_index() == Some(entry_index) {
        hash ^= 0x9e37_79b9_7f4a_7c15;
    }
    let plain_first_marker = state.final_assistant_plain_first_marker(entry_index);
    match plain_first_marker {
        1 => {
            hash ^= 0x517c_c1b7_dae5_8a2d;
            if state.transcript_selection_active() {
                hash ^= 0x3c8b_a73d_142f_e9b6;
            }
        }
        2 => hash ^= 0xa24f_9c3e_65b1_d47a,
        _ => {}
    }
    if let Some(timestamp) = state.transcript_timestamp(entry_index) {
        hash = hash_combine(hash, timestamp.timestamp() as u64);
        hash = hash_combine(hash, u64::from(timestamp.timestamp_subsec_nanos()));
    }
    if let Some(absolute_index) = state.transcript_absolute_index(entry_index)
        && let Some(link) = state.transcript_activity_links.get(&absolute_index)
    {
        hash = hash_combine(hash, stable_hash(link.activity_id.as_str().as_bytes()));
        hash = hash_combine(hash, stable_hash(link.tool_name.as_bytes()));
        if matches!(link.tool_name.as_str(), "bash" | "shell") {
            // A shell result is rendered as a full bash-mode response only when its
            // preceding transcript row is a bash command. Include that derived bit so
            // front-pruning (which changes the local predecessor) cannot reuse a stale card.
            let bash_mode_response = is_bash_mode_response_card(state, entry_index, Some(link));
            hash = hash_combine(hash, if bash_mode_response { 1 } else { 0 });
        }
    }
    hash
}

pub(super) fn hash_combine(left: u64, right: u64) -> u64 {
    left ^ right
        .wrapping_add(0x9e37_79b9_7f4a_7c15)
        .wrapping_add(left << 6)
        .wrapping_add(left >> 2)
}

fn project_entry(state: &MissionControlState, entry_index: usize, entry: &str) -> TranscriptCard {
    #[cfg(any(test, debug_assertions))]
    state.perf.increment_projected_cards();
    #[cfg(not(any(test, debug_assertions)))]
    crate::tui::perf::increment_projected_cards();
    #[cfg(test)]
    PROJECT_ENTRY_COUNT.with(|count| count.set(count.get().saturating_add(1)));

    let link = state
        .transcript_absolute_index(entry_index)
        .and_then(|index| state.transcript_activity_links.get(&index))
        .cloned();
    let id = TranscriptCardId { entry_index };
    let active_assistant = state.active_assistant_transcript_index() == Some(entry_index);

    if let Some((_, kind, body)) = transcript::transcript_entry_parts(entry) {
        let card = match kind {
            "you" => basic_card(id, TranscriptCardRole::UserPrompt, "", body),
            "bash" => basic_card(id, TranscriptCardRole::Bash, "Bash", body),
            "thinking" => basic_card(id, TranscriptCardRole::Reasoning, "Reasoning", body),
            "assistant" => assistant_card(
                id,
                body,
                active_assistant,
                !state.transcript_selection_active()
                    && state.final_assistant_plain_first_marker(entry_index) == 1,
            ),
            "tool" => {
                if link
                    .as_ref()
                    .is_some_and(|link| link.tool_name == "view_image")
                {
                    view_image_card(state, id, link, body)
                } else if link.as_ref().is_some_and(|link| link.tool_name == "write") {
                    write_card(state, id, link, body)
                } else if link
                    .as_ref()
                    .is_some_and(|link| link.tool_name == "hash_edit")
                {
                    hash_edit_card(state, id, link, body)
                } else if link.as_ref().is_some_and(|link| link.tool_name == "read") {
                    read_card(state, id, link, body)
                } else if link
                    .as_ref()
                    .is_some_and(|link| matches!(link.tool_name.as_str(), "bash" | "shell"))
                    && !is_bash_mode_response_card(state, entry_index, link.as_ref())
                {
                    bash_card(state, id, link, body)
                } else if link.as_ref().is_some_and(|link| {
                    link.tool_name == crate::tools::contract::tool_name::BROWSER
                }) {
                    browser_card(state, id, link, body)
                } else if link.as_ref().is_some_and(|link| {
                    link.tool_name == crate::tools::contract::tool_name::AST_GREP
                }) {
                    ast_grep_card(state, id, link, body)
                } else if link.as_ref().is_some_and(|link| {
                    link.tool_name == crate::tools::contract::tool_name::CODE_SEARCH
                }) {
                    search_card(
                        state,
                        id,
                        link,
                        body,
                        TranscriptCardRole::CodeSearch,
                        "Code Search",
                    )
                } else if link.as_ref().is_some_and(|link| {
                    link.tool_name == crate::tools::contract::tool_name::WEB_SEARCH
                }) {
                    search_card(
                        state,
                        id,
                        link,
                        body,
                        TranscriptCardRole::WebSearch,
                        "Web Search",
                    )
                } else if link
                    .as_ref()
                    .is_some_and(|link| matches!(link.tool_name.as_str(), "grep" | "ffgrep"))
                {
                    grep_card(state, id, link, body)
                } else if link
                    .as_ref()
                    .is_some_and(|link| link.tool_name == "list_files")
                {
                    list_files_card(state, id, link, body)
                } else if link.as_ref().is_some_and(|link| {
                    link.tool_name == crate::tools::contract::tool_name::REPO_MAP
                }) {
                    repo_map_card(state, id, link, body)
                } else if link
                    .as_ref()
                    .is_some_and(|link| matches!(link.tool_name.as_str(), "find" | "fffind"))
                {
                    find_card(state, id, link, body)
                } else {
                    tool_card(state, id, link, body)
                }
            }
            "error" => basic_card(id, TranscriptCardRole::Error, "Error", body),
            "session" => basic_card(id, TranscriptCardRole::Session, "Session", body),
            "compact" => basic_card(id, TranscriptCardRole::Compaction, "Compaction", body),
            _ => legacy_diagnostic_card(id, entry),
        };
        return normalize_projected_card(card);
    }

    if let Some(body) = entry.strip_prefix("hook: ") {
        return basic_card(id, TranscriptCardRole::Diagnostic, "Hook diagnostic", body);
    }
    if let Some(body) = entry
        .strip_prefix("canceled: ")
        .or_else(|| entry.strip_prefix("cancelled: "))
    {
        return TranscriptCard {
            status: TranscriptCardStatus::Canceled,
            subagent_card: None,
            ..basic_card(id, TranscriptCardRole::Diagnostic, "Canceled", body)
        };
    }
    if let Some((level, body)) = entry.split_once(": ") {
        let normalized = level.trim().to_ascii_lowercase();
        if matches!(normalized.as_str(), "info" | "warn" | "warning") {
            return basic_card(id, TranscriptCardRole::Diagnostic, level.trim(), body);
        }
        if normalized == "error" {
            return basic_card(id, TranscriptCardRole::Error, "Error", body);
        }
    }
    legacy_diagnostic_card(id, entry)
}

fn basic_card(
    id: TranscriptCardId,
    role: TranscriptCardRole,
    title: impl Into<String>,
    body: &str,
) -> TranscriptCard {
    let body = transcript::sanitize_preview(body.trim_end_matches('\n'));
    let body = if matches!(
        role,
        TranscriptCardRole::Session | TranscriptCardRole::Error
    ) {
        normalize_inline_separators(&body)
    } else {
        body
    };
    TranscriptCard {
        id,
        role,
        status: if role == TranscriptCardRole::Error {
            TranscriptCardStatus::Failed
        } else {
            TranscriptCardStatus::None
        },
        title: title.into(),
        metadata: Vec::new(),
        body,
        assistant_lines: Vec::new(),
        children: Vec::new(),
        subagent_card: None,
    }
}

fn normalize_projected_card(mut card: TranscriptCard) -> TranscriptCard {
    debug_assert!(
        !card
            .title
            .trim_start()
            .starts_with(['✓', '✗', '●', '⟳', '○', '⊘'])
    );
    card.title = normalize_inline_separators(card.title.trim_start());
    if card.status == TranscriptCardStatus::Canceled
        && matches!(
            card.role,
            TranscriptCardRole::Browser
                | TranscriptCardRole::Bash
                | TranscriptCardRole::Read
                | TranscriptCardRole::Tool
                | TranscriptCardRole::Write
                | TranscriptCardRole::ViewImage
                | TranscriptCardRole::HashEdit
                | TranscriptCardRole::Grep
                | TranscriptCardRole::AstGrep
                | TranscriptCardRole::CodeSearch
                | TranscriptCardRole::WebSearch
                | TranscriptCardRole::Find
                | TranscriptCardRole::ListFiles
                | TranscriptCardRole::RepoMap
        )
        && !card.title.ends_with(" • canceled")
    {
        card.title.push_str(" • canceled");
    }
    card
}

fn assistant_card(
    id: TranscriptCardId,
    body: &str,
    streaming: bool,
    plain_first_final: bool,
) -> TranscriptCard {
    let body = transcript::sanitize_preview(body.trim_end_matches('\n'));
    let assistant_lines = render(
        &body,
        if streaming || plain_first_final {
            RenderInputKind::Plain
        } else {
            RenderInputKind::Markdown
        },
    );
    TranscriptCard {
        id,
        role: TranscriptCardRole::Assistant,
        status: if streaming {
            TranscriptCardStatus::Running
        } else {
            TranscriptCardStatus::Success
        },
        title: if streaming {
            "Agent …".to_string()
        } else {
            "Agent".to_string()
        },
        metadata: Vec::new(),
        body,
        assistant_lines,
        children: Vec::new(),
        subagent_card: None,
    }
}

fn write_card(
    state: &MissionControlState,
    id: TranscriptCardId,
    link: Option<TranscriptActivityLink>,
    body: &str,
) -> TranscriptCard {
    use crate::tools::contract::{arg_key, metadata_key};
    let node = link
        .as_ref()
        .and_then(|link| state.nodes.get(&link.activity_id));
    let detail = node.and_then(|node| node.tool_detail.as_ref());
    let mut status = node
        .map(|node| transcript_status_from_activity(node.status))
        .or_else(|| detail.map(|detail| transcript_status_from_activity(detail.status)))
        .unwrap_or_else(|| status_from_tool_body(body));
    if status == TranscriptCardStatus::Failed && tool_was_canceled(detail) {
        status = TranscriptCardStatus::Canceled;
    }
    let metadata = detail.map(|detail| &detail.metadata);
    let params = detail.map(|detail| &detail.params);
    let path = if status == TranscriptCardStatus::Success {
        metadata
            .and_then(|value| value.get(metadata_key::PATH))
            .and_then(serde_json::Value::as_str)
            .or_else(|| {
                params
                    .and_then(|value| value.get(arg_key::PATH))
                    .and_then(serde_json::Value::as_str)
            })
    } else {
        params
            .and_then(|value| value.get(arg_key::PATH))
            .and_then(serde_json::Value::as_str)
    }
    .map(sanitized_single_line)
    .map(|path| truncate_preview_line(&path, PREVIEW_LINE_MAX_DISPLAY_WIDTH))
    .unwrap_or_default();
    let bytes = (status == TranscriptCardStatus::Success)
        .then(|| {
            metadata
                .and_then(|value| value.get(metadata_key::BYTES))
                .and_then(serde_json::Value::as_u64)
        })
        .flatten();
    let title = match status {
        TranscriptCardStatus::Success => bytes.map_or_else(
            || "Write".to_string(),
            |bytes| format!("Write • {bytes} bytes"),
        ),
        TranscriptCardStatus::Canceled => "Write • canceled".to_string(),
        _ => "Write".to_string(),
    };
    let body = match status {
        TranscriptCardStatus::Canceled => [path.as_str(), "Canceled before completion"]
            .into_iter()
            .filter(|row| !row.is_empty())
            .collect::<Vec<_>>()
            .join("\n"),
        TranscriptCardStatus::Failed => {
            let error = bounded_error_line(detail.map_or(body, |detail| detail.output.as_ref()));
            [path, error]
                .into_iter()
                .filter(|row| !row.is_empty())
                .collect::<Vec<_>>()
                .join("\n")
        }
        _ => path,
    };
    TranscriptCard {
        id,
        role: TranscriptCardRole::Write,
        status,
        title,
        metadata: Vec::new(),
        body,
        assistant_lines: Vec::new(),
        children: Vec::new(),
        subagent_card: None,
    }
}

fn view_image_card(
    state: &MissionControlState,
    id: TranscriptCardId,
    link: Option<TranscriptActivityLink>,
    body: &str,
) -> TranscriptCard {
    use crate::tools::contract::{arg_key, metadata_key};
    let detail = link
        .as_ref()
        .and_then(|link| state.nodes.get(&link.activity_id))
        .and_then(|node| node.tool_detail.as_ref());
    let metadata = detail.map(|detail| &detail.metadata);
    let status = detail
        .map(|detail| transcript_status_from_activity(detail.status))
        .or_else(|| {
            link.as_ref()
                .and_then(|link| state.nodes.get(&link.activity_id))
                .map(|node| transcript_status_from_activity(node.status))
        })
        .unwrap_or_else(|| status_from_tool_body(body));
    let source_path = metadata
        .and_then(|value| value.get(metadata_key::PATH))
        .and_then(serde_json::Value::as_str)
        .or_else(|| {
            detail
                .and_then(|detail| detail.params.get(arg_key::PATH))
                .and_then(serde_json::Value::as_str)
        });
    let path = source_path.map(sanitized_single_line);
    let mut card_metadata = Vec::new();
    if let Some(provider) = metadata
        .and_then(|value| value.get(metadata_key::PROVIDER))
        .and_then(serde_json::Value::as_str)
    {
        card_metadata.push(format!("provider {}", sanitized_single_line(provider)));
    }
    if let Some(model) = metadata
        .and_then(|value| value.get(metadata_key::MODEL))
        .and_then(serde_json::Value::as_str)
    {
        card_metadata.push(format!("model {}", sanitized_single_line(model)));
    }
    if let Some(bytes) = metadata
        .and_then(|value| value.get(metadata_key::IMAGE_BYTES))
        .and_then(serde_json::Value::as_u64)
    {
        card_metadata.push(format!("{bytes} bytes"));
    }
    if let Some(chars) = metadata
        .and_then(|value| value.get(metadata_key::PROMPT_CHARS))
        .and_then(serde_json::Value::as_u64)
    {
        card_metadata.push(format!("prompt {chars} chars"));
    }
    if metadata
        .and_then(|value| value.get(metadata_key::TRUNCATED))
        .and_then(serde_json::Value::as_bool)
        == Some(true)
    {
        card_metadata.push("response truncated".to_string());
    }
    let response = if status == TranscriptCardStatus::Success {
        let source = detail
            .map(|detail| detail.output.as_ref())
            .filter(|output| !output.trim().is_empty())
            .unwrap_or("");
        bounded_preview_lines(source)
    } else if matches!(
        status,
        TranscriptCardStatus::Failed | TranscriptCardStatus::Canceled
    ) {
        let source = detail.map(|detail| detail.output.as_ref()).unwrap_or(body);
        bounded_error_line(source)
    } else {
        String::new()
    };
    let title = if status == TranscriptCardStatus::Canceled {
        "View Image • canceled"
    } else {
        "View Image"
    };
    if let Some(path) = path {
        card_metadata.insert(0, path);
    }
    TranscriptCard {
        id,
        role: TranscriptCardRole::ViewImage,
        status,
        title: title.to_string(),
        metadata: card_metadata,
        body: response,
        assistant_lines: Vec::new(),
        children: Vec::new(),
        subagent_card: None,
    }
}
fn bounded_preview_lines(text: &str) -> String {
    let lines = text
        .lines()
        .map(|line| {
            truncate_preview_line(
                &transcript::sanitize_preview(line),
                PREVIEW_LINE_MAX_DISPLAY_WIDTH,
            )
        })
        .collect::<Vec<_>>();
    if lines.len() <= TOOL_PREVIEW_LINES {
        return lines.join("\n");
    }
    format!(
        "{}\n… response preview limited to {TOOL_PREVIEW_LINES} lines",
        lines[..TOOL_PREVIEW_LINES].join("\n")
    )
}

fn bounded_error_line(text: &str) -> String {
    let line = text
        .lines()
        .find(|line| !line.trim().is_empty())
        .unwrap_or("operation failed");
    truncate_preview_line(
        &transcript::sanitize_preview(line),
        PREVIEW_LINE_MAX_DISPLAY_WIDTH,
    )
}

fn hash_edit_running_ops(input: &str) -> Vec<String> {
    crate::tools::hash_edit_operation_summaries(input)
        .into_iter()
        .map(|operation| match operation {
            crate::tools::HashEditOperationSummary::Update { path } => {
                format!("Update {}", sanitized_single_line(&path))
            }
            crate::tools::HashEditOperationSummary::Move { path, destination } => format!(
                "Move {} → {}",
                sanitized_single_line(&path),
                sanitized_single_line(&destination)
            ),
            crate::tools::HashEditOperationSummary::Delete { path } => {
                format!("Delete {}", sanitized_single_line(&path))
            }
        })
        .collect()
}

fn hash_edit_card(
    state: &MissionControlState,
    id: TranscriptCardId,
    link: Option<TranscriptActivityLink>,
    body: &str,
) -> TranscriptCard {
    let node = link
        .as_ref()
        .and_then(|link| state.nodes.get(&link.activity_id));
    let detail = node.and_then(|node| node.tool_detail.as_ref());
    let metadata = detail.map(|detail| &detail.metadata);
    let error_kind = hash_edit_metadata_str(metadata, "error_kind");
    let outcome = hash_edit_metadata_str(metadata, "outcome");
    let mut status = node
        .map(|node| transcript_status_from_activity(node.status))
        .or_else(|| detail.map(|detail| transcript_status_from_activity(detail.status)))
        .unwrap_or_else(|| status_from_tool_body(body));
    if error_kind == Some("canceled") && outcome != Some("partial") {
        status = TranscriptCardStatus::Canceled;
    }
    let files = metadata
        .and_then(|metadata| metadata.get("files"))
        .and_then(serde_json::Value::as_array);
    let added = hash_edit_metadata_usize(metadata, "added").unwrap_or(0);
    let removed = hash_edit_metadata_usize(metadata, "removed").unwrap_or(0);
    let stale = outcome == Some("stale_tag") || error_kind == Some("stale_tag");
    let partial = outcome == Some("partial");
    let (title, lines) = if status == TranscriptCardStatus::Running {
        let operations = detail
            .and_then(|detail| detail.params.get("input"))
            .and_then(serde_json::Value::as_str)
            .map(hash_edit_running_ops)
            .unwrap_or_default();
        ("Hash Edit".to_string(), hash_edit_bounded_rows(operations))
    } else if status == TranscriptCardStatus::Canceled {
        (
            "Hash Edit • canceled".to_string(),
            vec!["Canceled before completion".to_string()],
        )
    } else if stale {
        let path = hash_edit_metadata_str(metadata, "path")
            .map(sanitized_single_line)
            .unwrap_or_default();
        let expected = hash_edit_metadata_str(metadata, "expected_tag")
            .map(sanitized_single_line)
            .unwrap_or_default();
        let current = hash_edit_metadata_str(metadata, "current_tag")
            .map(sanitized_single_line)
            .unwrap_or_default();
        (
            "Hash Edit • stale tag".to_string(),
            vec![
                path,
                format!("Expected #{expected} · current #{current}"),
                "Re-read file, then retry.".to_string(),
            ],
        )
    } else if partial {
        let committed = hash_edit_metadata_usize(metadata, "committed").unwrap_or(0);
        let changed = hash_edit_metadata_usize(metadata, "changed").unwrap_or(committed);
        let sections = hash_edit_metadata_usize(metadata, "sections")
            .unwrap_or_else(|| files.map_or(0, Vec::len));
        let rows = files
            .map(|files| {
                files
                    .iter()
                    .filter_map(hash_edit_partial_row)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let mut rows = hash_edit_bounded_rows(rows);
        rows.push(format!(
            "Changes to {changed} {} remain on disk.",
            plural(changed, "file", "files")
        ));
        (format!("Hash Edit • partial {committed}/{sections}"), rows)
    } else if status == TranscriptCardStatus::Failed {
        let mut rows = Vec::new();
        if let Some(path) = hash_edit_failure_path(detail, files) {
            rows.push(path);
        }
        rows.push(
            detail
                .and_then(|detail| first_non_empty_line(detail.output.as_ref()))
                .unwrap_or_else(|| "hash_edit failed".to_string()),
        );
        ("Hash Edit".to_string(), rows)
    } else {
        let total = files.map_or(0, Vec::len);
        let operations = files
            .map(|files| {
                files
                    .iter()
                    .filter_map(hash_edit_success_row)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let mut rows = hash_edit_bounded_rows(operations);
        let title = hash_edit_success_title(files, added, removed);
        let contains_delete = files.is_some_and(|files| {
            files.iter().any(|file| {
                file.get("operation").and_then(serde_json::Value::as_str) == Some("delete")
            })
        });
        if !contains_delete
            && (added > 0 || removed > 0)
            && let Some(diff) = detail.and_then(|detail| detail.applied_diff.as_deref())
        {
            rows.extend(hash_edit_diff_preview(
                diff,
                metadata
                    .and_then(|metadata| metadata.get("diff_truncated"))
                    .and_then(serde_json::Value::as_bool)
                    .unwrap_or(false),
            ));
        }
        debug_assert!(total == 0 || !rows.is_empty());
        (title, rows)
    };
    TranscriptCard {
        id,
        role: TranscriptCardRole::HashEdit,
        status,
        title,
        metadata: Vec::new(),
        body: lines.join("\n"),
        assistant_lines: Vec::new(),
        children: Vec::new(),
        subagent_card: None,
    }
}

fn hash_edit_metadata_str<'a>(
    metadata: Option<&'a serde_json::Value>,
    key: &str,
) -> Option<&'a str> {
    metadata?.get(key)?.as_str()
}

fn hash_edit_metadata_usize(metadata: Option<&serde_json::Value>, key: &str) -> Option<usize> {
    metadata?
        .get(key)?
        .as_u64()
        .and_then(|value| usize::try_from(value).ok())
}

fn hash_edit_bounded_rows(mut rows: Vec<String>) -> Vec<String> {
    if rows.len() <= TOOL_PREVIEW_LINES {
        return rows;
    }
    let remaining = rows.len() - TOOL_PREVIEW_LINES;
    rows.truncate(TOOL_PREVIEW_LINES);
    rows.push(format!("… {remaining} more files"));
    rows
}

fn hash_edit_success_title(
    files: Option<&Vec<serde_json::Value>>,
    added: usize,
    removed: usize,
) -> String {
    let total = files.map_or(0, Vec::len);
    if total > 1 {
        let all_noop = files.is_some_and(|files| {
            files.iter().all(|file| {
                file.get("operation").and_then(serde_json::Value::as_str) == Some("noop")
            })
        });
        return if all_noop {
            format!("Hash Edit • {total} files • no changes")
        } else {
            format!("Hash Edit • {total} files • +{added} −{removed}")
        };
    }
    match files
        .and_then(|files| files.first())
        .and_then(|file| file.get("operation"))
        .and_then(serde_json::Value::as_str)
    {
        Some("move") if added + removed > 0 => {
            format!("Hash Edit • moved • +{added} −{removed}")
        }
        Some("move") => "Hash Edit • moved".to_string(),
        Some("delete") => format!("Hash Edit • deleted • −{removed}"),
        Some("noop") => "Hash Edit • no changes".to_string(),
        Some("update") => format!("Hash Edit • +{added} −{removed}"),
        _ => "Hash Edit".to_string(),
    }
}

fn hash_edit_partial_row(value: &serde_json::Value) -> Option<String> {
    let path = value
        .get("path")
        .and_then(serde_json::Value::as_str)
        .map(sanitized_single_line)?;
    let status = value
        .get("status")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("");
    match status {
        "committed" => hash_edit_success_row(value).map(|row| format!("✓ {row}")),
        "failed"
        | "committed_but_undurable"
        | "committed_with_error"
        | "destination_written_source_retained"
        | "partially_applied" => Some(format!(
            "✗ {path} · {}",
            value
                .get("error")
                .and_then(serde_json::Value::as_str)
                .and_then(first_non_empty_line)
                .unwrap_or_else(|| "error".to_string())
        )),
        _ => Some(format!("○ {path} · not written")),
    }
}

fn hash_edit_success_row(value: &serde_json::Value) -> Option<String> {
    let path = value
        .get("path")
        .and_then(serde_json::Value::as_str)
        .map(sanitized_single_line)?;
    match value.get("operation").and_then(serde_json::Value::as_str) {
        Some("move") => Some(format!(
            "Moved {path} → {}",
            value
                .get("destination")
                .and_then(serde_json::Value::as_str)
                .map(sanitized_single_line)
                .unwrap_or_default()
        )),
        Some("delete") => Some(format!("Deleted {path}")),
        Some("noop") => Some(format!("Unchanged {path}")),
        _ => Some(format!("Updated {path}")),
    }
}

fn hash_edit_failure_path(
    detail: Option<&crate::output::ToolActivityDetail>,
    files: Option<&Vec<serde_json::Value>>,
) -> Option<String> {
    files
        .and_then(|files| files.first())
        .and_then(|file| file.get("path"))
        .and_then(serde_json::Value::as_str)
        .map(sanitized_single_line)
        .or_else(|| {
            detail
                .and_then(|detail| detail.metadata.get("path"))
                .and_then(serde_json::Value::as_str)
                .map(sanitized_single_line)
        })
        .or_else(|| {
            detail
                .and_then(|detail| detail.params.get("input"))
                .and_then(serde_json::Value::as_str)
                .map(hash_edit_running_ops)
                .and_then(|rows| rows.first().cloned())
                .and_then(|row| row.split_once(' ').map(|(_, path)| path.to_string()))
        })
}

fn hash_edit_diff_preview(diff: &str, diff_truncated: bool) -> Vec<String> {
    let mut changed = Vec::new();
    let mut header_rows_remaining = 0usize;
    for line in diff.lines() {
        if line.starts_with("diff --git ") {
            header_rows_remaining = 2;
            continue;
        }
        if header_rows_remaining > 0 {
            header_rows_remaining -= 1;
            continue;
        }
        if line.starts_with("--- a/")
            || line == "--- /dev/null"
            || line.starts_with("+++ b/")
            || line == "+++ /dev/null"
        {
            continue;
        }
        if !(line.starts_with('+') || line.starts_with('-')) {
            continue;
        }
        let safe = transcript::sanitize_preview(line);
        changed.push(truncate_preview_line(&safe, PREVIEW_LINE_MAX_DISPLAY_WIDTH));
    }
    let limited = diff_truncated || changed.len() > TOOL_PREVIEW_LINES;
    changed.truncate(TOOL_PREVIEW_LINES);
    if limited {
        changed.push("… diff preview limited to 4 changed lines".to_string());
    }
    changed
}

fn read_card(
    state: &MissionControlState,
    id: TranscriptCardId,
    link: Option<TranscriptActivityLink>,
    body: &str,
) -> TranscriptCard {
    let node = link
        .as_ref()
        .and_then(|link| state.nodes.get(&link.activity_id));
    let detail = node.and_then(|node| node.tool_detail.as_ref());
    let status = node
        .map(|node| transcript_status_from_activity(node.status))
        .or_else(|| detail.map(|detail| transcript_status_from_activity(detail.status)))
        .unwrap_or_else(|| status_from_tool_body(body));
    let targets = detail
        .and_then(|detail| read_targets(&detail.params))
        .unwrap_or_default();
    let results = detail
        .and_then(|detail| detail.metadata.get("results"))
        .and_then(serde_json::Value::as_array);
    let total = read_usize(detail, "files")
        .unwrap_or_else(|| results.map_or(targets.len(), Vec::len).max(targets.len()));
    let succeeded = read_usize(detail, "succeeded").unwrap_or_else(|| {
        results.map_or(0, |items| {
            items
                .iter()
                .filter(|item| {
                    item.get("success").and_then(serde_json::Value::as_bool) == Some(true)
                })
                .count()
        })
    });
    let failed = read_usize(detail, "failed").unwrap_or_else(|| total.saturating_sub(succeeded));
    let omitted = read_usize(detail, "omitted").unwrap_or(0);
    let incomplete = failed > 0 || omitted > 0 || succeeded < total;
    let multi = total > 1;
    let successful_truncation = read_has_successful_truncation(detail, results, multi);
    let title = if multi {
        match status {
            TranscriptCardStatus::Success if incomplete => {
                format!("Read • {succeeded}/{total} resources")
            }
            _ => format!("Read • {total} resources"),
        }
    } else if status == TranscriptCardStatus::Success && successful_truncation {
        "Read • truncated".to_string()
    } else {
        "Read".to_string()
    };
    let card_body = if status == TranscriptCardStatus::Canceled {
        targets
            .iter()
            .cloned()
            .chain(std::iter::once("Canceled before completion".to_string()))
            .collect::<Vec<_>>()
            .join("\n")
    } else if status == TranscriptCardStatus::Running {
        targets.join("\n")
    } else if multi {
        read_multi_body(&targets, results)
    } else {
        let target = targets.first().cloned().unwrap_or_default();
        if status == TranscriptCardStatus::Failed {
            let error = detail
                .and_then(read_single_error)
                .unwrap_or_else(|| "read failed".to_string());
            format!("{target}\n{error}")
        } else {
            format!("{target}\n{} lines", read_line_count(detail))
        }
    };
    TranscriptCard {
        id,
        role: TranscriptCardRole::Read,
        status,
        title,
        metadata: Vec::new(),
        body: sanitize_display_controls(&card_body),
        assistant_lines: Vec::new(),
        children: Vec::new(),
        subagent_card: None,
    }
}

fn read_targets(params: &serde_json::Value) -> Option<Vec<String>> {
    params
        .get("paths")
        .and_then(serde_json::Value::as_array)
        .map(|paths| {
            paths
                .iter()
                .filter_map(serde_json::Value::as_str)
                .map(sanitize_read_target)
                .collect()
        })
        .or_else(|| {
            params
                .get("path")
                .and_then(serde_json::Value::as_str)
                .map(|path| vec![sanitize_read_target(path)])
        })
}

fn sanitize_read_target(text: &str) -> String {
    sanitize_display_controls(text)
        .chars()
        .filter(|character| !character.is_control())
        .collect()
}

fn read_multi_body(targets: &[String], results: Option<&Vec<serde_json::Value>>) -> String {
    targets
        .iter()
        .enumerate()
        .map(|(index, target)| {
            let result = results.and_then(|items| items.get(index));
            if result
                .and_then(|item| item.get("success"))
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false)
            {
                if result
                    .and_then(|item| item.get("truncated"))
                    .and_then(serde_json::Value::as_bool)
                    .unwrap_or(false)
                {
                    format!("△ {target}\n  result truncated")
                } else {
                    format!("✓ {target}")
                }
            } else {
                format!(
                    "✗ {target}\n  {}",
                    result
                        .and_then(|item| item.get("error"))
                        .and_then(serde_json::Value::as_str)
                        .and_then(read_first_non_empty_line)
                        .unwrap_or_else(|| "read failed".to_string())
                )
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn read_has_successful_truncation(
    detail: Option<&crate::output::ToolActivityDetail>,
    results: Option<&Vec<serde_json::Value>>,
    multi: bool,
) -> bool {
    if !multi
        && detail
            .and_then(|detail| detail.metadata.get("truncated"))
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false)
    {
        return true;
    }
    results.is_some_and(|items| {
        items.iter().any(|item| {
            item.get("success").and_then(serde_json::Value::as_bool) == Some(true)
                && item.get("truncated").and_then(serde_json::Value::as_bool) == Some(true)
        })
    })
}

fn read_usize(detail: Option<&crate::output::ToolActivityDetail>, key: &str) -> Option<usize> {
    detail?
        .metadata
        .get(key)?
        .as_u64()
        .and_then(|value| usize::try_from(value).ok())
}

fn read_single_error(detail: &crate::output::ToolActivityDetail) -> Option<String> {
    detail
        .metadata
        .get("error")
        .and_then(serde_json::Value::as_str)
        .and_then(read_first_non_empty_line)
        .or_else(|| read_first_non_empty_line(detail.output.as_ref()))
}

fn read_first_non_empty_line(text: &str) -> Option<String> {
    sanitize_display_controls(text)
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(str::to_string)
}

fn read_line_count(detail: Option<&crate::output::ToolActivityDetail>) -> usize {
    let seen_lines = detail
        .and_then(|detail| {
            detail.metadata.get("hashline_seen_lines").or_else(|| {
                detail
                    .metadata
                    .get("results")
                    .and_then(serde_json::Value::as_array)
                    .and_then(|results| results.first())
                    .and_then(|result| result.get("hashline_seen_lines"))
            })
        })
        .and_then(serde_json::Value::as_array)
        .map(Vec::len);
    seen_lines.unwrap_or_else(|| detail.map_or(0, |detail| detail.output.lines().count()))
}

fn browser_card(
    state: &MissionControlState,
    id: TranscriptCardId,
    link: Option<TranscriptActivityLink>,
    body: &str,
) -> TranscriptCard {
    use crate::tools::{browser_command_summary, contract::metadata_key};
    let node = link
        .as_ref()
        .and_then(|link| state.nodes.get(&link.activity_id));
    let detail = node.and_then(|node| node.tool_detail.as_ref());
    let metadata = detail.map(|detail| &detail.metadata);
    let params = detail.map(|detail| &detail.params);
    let current_status = node
        .map(|node| transcript_status_from_activity(node.status))
        .or_else(|| detail.map(|detail| transcript_status_from_activity(detail.status)))
        .unwrap_or_else(|| status_from_tool_body(body));
    let explicit_canceled = node.is_some_and(|node| node.status == ActivityStatus::Canceled)
        || detail.is_some_and(|detail| detail.status == ActivityStatus::Canceled);
    let canceled_fallback = current_status == TranscriptCardStatus::Failed
        && detail.is_some_and(|detail| detail.output.trim() == "prompt canceled");
    let canceled = explicit_canceled || canceled_fallback;
    let timed_out = metadata_bool(metadata, metadata_key::TIMED_OUT);
    let truncated = metadata_bool(metadata, metadata_key::TRUNCATED)
        || metadata_bool(metadata, metadata_key::STDOUT_TRUNCATED)
        || metadata_bool(metadata, metadata_key::STDERR_TRUNCATED);
    let cleanup_incomplete = metadata
        .and_then(|metadata| metadata.get(metadata_key::CLEANUP_WARNING))
        .and_then(serde_json::Value::as_str)
        .is_some_and(|warning| !warning.trim().is_empty());
    let status = if canceled {
        TranscriptCardStatus::Canceled
    } else if timed_out || truncated || cleanup_incomplete {
        TranscriptCardStatus::Failed
    } else {
        current_status
    };
    let command = params
        .and_then(|params| params.get(crate::tools::contract::arg_key::COMMAND))
        .and_then(serde_json::Value::as_str)
        .or_else(|| {
            metadata
                .and_then(|metadata| metadata.get(metadata_key::COMMAND))
                .and_then(serde_json::Value::as_str)
        });
    let summary = command.and_then(browser_command_summary);
    let action = summary
        .as_ref()
        .and_then(|summary| supported_browser_action(&summary.action))
        .or_else(|| {
            metadata
                .and_then(|metadata| metadata.get(metadata_key::ACTION))
                .and_then(serde_json::Value::as_str)
                .and_then(supported_browser_action)
        });
    let screenshot_path = if status == TranscriptCardStatus::Success && action == Some("screenshot")
    {
        metadata
            .and_then(|value| value.get(metadata_key::SCREENSHOT_PATH))
            .and_then(serde_json::Value::as_str)
            .filter(|path| !path.is_empty())
            .map(std::path::PathBuf::from)
            .filter(|path| path.is_absolute())
    } else {
        None
    };
    let mut title = browser_title(status, action, timed_out, truncated);
    if canceled {
        title.push_str(" · canceled");
    }
    let mut rows = Vec::new();
    if let Some(context) = summary
        .as_ref()
        .and_then(|summary| summary.context.as_ref())
    {
        rows.push(context.clone());
    }
    let mode = metadata
        .and_then(|metadata| metadata.get(metadata_key::MODE))
        .and_then(serde_json::Value::as_str)
        .or_else(|| {
            params
                .and_then(|params| params.get(crate::tools::contract::arg_key::MODE))
                .and_then(serde_json::Value::as_str)
        })
        .filter(|mode| matches!(*mode, "headless" | "headed" | "connect"))
        .unwrap_or("headless");
    rows.push(format!("mode {mode}"));
    let ignore_https_errors = metadata
        .and_then(|metadata| metadata.get(metadata_key::IGNORE_HTTPS_ERRORS))
        .and_then(serde_json::Value::as_bool)
        .or_else(|| {
            params
                .and_then(|params| params.get(crate::tools::contract::arg_key::IGNORE_HTTPS_ERRORS))
                .and_then(serde_json::Value::as_bool)
        })
        .unwrap_or(false);
    if ignore_https_errors {
        rows.push("HTTPS errors ignored".to_string());
    }
    if let Some(path) = screenshot_path
        .as_ref()
        .map(|path| path.display().to_string())
    {
        rows.push(format!("saved {}", sanitized_single_line(&path)));
    } else if status == TranscriptCardStatus::Failed {
        let cleanup_is_primary = cleanup_incomplete
            && !timed_out
            && !truncated
            && metadata
                .and_then(|metadata| metadata.get(metadata_key::EXIT_CODE))
                .and_then(serde_json::Value::as_i64)
                .is_none_or(|code| code == 0)
            && !detail.is_some_and(|detail| {
                detail.output.contains("dev-browser is not installed")
                    || detail.output.contains("dev-browser binary not found")
            });
        rows.push(browser_failure_reason(
            detail, metadata, timed_out, truncated,
        ));
        if cleanup_incomplete && !cleanup_is_primary {
            rows.push("browser cleanup incomplete".to_string());
        }
    } else if status == TranscriptCardStatus::Canceled {
        rows.push("canceled".to_string());
    }
    let body = rows
        .into_iter()
        .map(|row| {
            truncate_preview_line(
                &redact_sensitive_text(&transcript::sanitize_preview(&row)),
                PREVIEW_LINE_MAX_DISPLAY_WIDTH,
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    TranscriptCard {
        id,
        role: TranscriptCardRole::Browser,
        status,
        title,
        metadata: Vec::new(),
        body,
        assistant_lines: Vec::new(),
        children: Vec::new(),
        subagent_card: None,
    }
}

fn browser_failure_reason(
    detail: Option<&crate::output::ToolActivityDetail>,
    metadata: Option<&serde_json::Value>,
    timed_out: bool,
    truncated: bool,
) -> String {
    if timed_out {
        return "browser command timed out".to_string();
    }
    if truncated {
        return "browser output exceeded limits".to_string();
    }
    if detail.is_some_and(|detail| {
        detail.output.contains("dev-browser is not installed")
            || detail.output.contains("dev-browser binary not found")
    }) {
        return "Install dev-browser to continue".to_string();
    }
    if let Some(code) = metadata
        .and_then(|metadata| metadata.get(crate::tools::contract::metadata_key::EXIT_CODE))
        .and_then(serde_json::Value::as_i64)
        .filter(|code| *code != 0)
    {
        return format!("exit code {code}");
    }
    if metadata
        .and_then(|metadata| metadata.get(crate::tools::contract::metadata_key::CLEANUP_WARNING))
        .and_then(serde_json::Value::as_str)
        .is_some_and(|warning| !warning.trim().is_empty())
    {
        return "browser cleanup incomplete".to_string();
    }
    "browser command failed".to_string()
}

fn supported_browser_action(action: &str) -> Option<&'static str> {
    [
        "open",
        "snapshot",
        "click",
        "fill",
        "type",
        "select",
        "press",
        "scroll",
        "get",
        "wait",
        "screenshot",
        "close",
    ]
    .iter()
    .find(|candidate| **candidate == action)
    .copied()
}

fn browser_title(
    status: TranscriptCardStatus,
    action: Option<&str>,
    timed_out: bool,
    truncated: bool,
) -> String {
    let action = action.map(|action| {
        let mut chars = action.chars();
        chars.next().map_or_else(String::new, |first| {
            first.to_uppercase().collect::<String>() + chars.as_str()
        })
    });
    let mut title = "Browser".to_string();
    if let Some(action) = action {
        title.push_str(" • ");
        title.push_str(&action);
    }
    if timed_out && status == TranscriptCardStatus::Failed {
        title.push_str(" • timed out");
    } else if truncated && status == TranscriptCardStatus::Failed {
        title.push_str(" • output truncated");
    }
    title
}

fn metadata_bool(metadata: Option<&serde_json::Value>, key: &str) -> bool {
    metadata
        .and_then(|metadata| metadata.get(key))
        .and_then(serde_json::Value::as_bool)
        == Some(true)
}

fn bash_card(
    state: &MissionControlState,
    id: TranscriptCardId,
    link: Option<TranscriptActivityLink>,
    body: &str,
) -> TranscriptCard {
    let node = link
        .as_ref()
        .and_then(|link| state.nodes.get(&link.activity_id));
    let detail = node.and_then(|node| node.tool_detail.as_ref());
    let mut status = node
        .map(|node| transcript_status_from_activity(node.status))
        .or_else(|| detail.map(|detail| transcript_status_from_activity(detail.status)))
        .unwrap_or_else(|| status_from_tool_body(body));
    if status == TranscriptCardStatus::Failed && tool_was_canceled(detail) {
        status = TranscriptCardStatus::Canceled;
    }
    let timed_out = detail
        .and_then(|detail| detail.metadata.get("timed_out"))
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false);
    let exit_code = detail
        .and_then(|detail| detail.metadata.get("exit_code"))
        .and_then(serde_json::Value::as_i64);
    let command = detail
        .and_then(bash_command)
        .or_else(|| node.and_then(|node| bash_command_from_preview(&node.preview)))
        .or_else(|| node.and_then(|node| bash_command_from_activity_label(&node.metadata.label)))
        .unwrap_or_default();
    let title = bash_title(status, timed_out, exit_code);
    let mut body_lines = Vec::new();
    if !command.is_empty() {
        body_lines.push(command);
    }
    match status {
        TranscriptCardStatus::Running => {}
        TranscriptCardStatus::Success => {
            let lines = bash_output_line_count(detail);
            body_lines.push(format!(
                "{lines} {}",
                if lines == 1 { "line" } else { "lines" }
            ));
        }
        TranscriptCardStatus::Failed if timed_out => {
            let timeout = detail
                .and_then(|detail| detail.params.get("timeout"))
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(30);
            body_lines.push(format!("timed out after {timeout}s"));
        }
        TranscriptCardStatus::Failed => body_lines.push(
            bash_failure_reason(detail)
                .or_else(|| node.and_then(|node| first_non_empty_line(&node.preview)))
                .unwrap_or_else(|| "command failed".to_string()),
        ),
        TranscriptCardStatus::Canceled => body_lines.push("canceled".to_string()),
        TranscriptCardStatus::None => {}
    }
    TranscriptCard {
        id,
        role: TranscriptCardRole::Bash,
        status,
        title,
        metadata: Vec::new(),
        body: body_lines.join("\n"),
        assistant_lines: Vec::new(),
        children: Vec::new(),
        subagent_card: None,
    }
}

fn bash_title(status: TranscriptCardStatus, timed_out: bool, exit_code: Option<i64>) -> String {
    if timed_out {
        return "Bash • timed out".to_string();
    }
    if matches!(
        status,
        TranscriptCardStatus::Success | TranscriptCardStatus::Failed
    ) && let Some(exit_code) = exit_code
    {
        format!("Bash • exit {exit_code}")
    } else if status == TranscriptCardStatus::Canceled {
        "Bash • canceled".to_string()
    } else {
        "Bash".to_string()
    }
}

fn bash_command(detail: &crate::output::ToolActivityDetail) -> Option<String> {
    ["command", "cmd"].iter().find_map(|key| {
        detail
            .params
            .get(key)
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|command| !command.is_empty())
            .map(str::to_string)
    })
}

fn bash_command_from_preview(preview: &str) -> Option<String> {
    preview.lines().find_map(|line| {
        line.strip_prefix("COMMAND:")
            .map(str::trim)
            .filter(|command| !command.is_empty())
            .map(transcript::sanitize_preview)
    })
}

fn bash_command_from_activity_label(label: &str) -> Option<String> {
    let label = label.trim();
    ["bash", "shell"].iter().find_map(|prefix| {
        label
            .strip_prefix(prefix)
            .map(str::trim)
            .filter(|command| !command.is_empty())
            .map(transcript::sanitize_preview)
    })
}

fn bash_output_line_count(detail: Option<&crate::output::ToolActivityDetail>) -> usize {
    ["stdout", "stderr"]
        .iter()
        .filter_map(|key| {
            detail?
                .metadata
                .get(key)
                .and_then(serde_json::Value::as_str)
        })
        .map(|stream| stream.lines().count())
        .sum()
}

fn bash_failure_reason(detail: Option<&crate::output::ToolActivityDetail>) -> Option<String> {
    let detail = detail?;
    detail
        .metadata
        .get("cleanup_warning")
        .and_then(serde_json::Value::as_str)
        .and_then(first_non_empty_line)
        .or_else(|| {
            (detail
                .metadata
                .get("stdout_truncated")
                .and_then(serde_json::Value::as_bool)
                == Some(true)
                || detail
                    .metadata
                    .get("stderr_truncated")
                    .and_then(serde_json::Value::as_bool)
                    == Some(true))
            .then(|| "output truncated".to_string())
        })
        .or_else(|| {
            detail
                .metadata
                .get("stderr")
                .and_then(serde_json::Value::as_str)
                .and_then(first_non_empty_line)
        })
        .or_else(|| bash_error_from_output(detail.output.as_ref()))
}

fn tool_was_canceled(detail: Option<&crate::output::ToolActivityDetail>) -> bool {
    detail.is_some_and(|detail| {
        detail
            .output
            .lines()
            .map(str::trim)
            .any(|line| line == "prompt canceled")
    })
}

fn bash_error_from_output(output: &str) -> Option<String> {
    output
        .lines()
        .map(str::trim)
        .find(|line| {
            !line.is_empty()
                && !matches!(*line, "stdout:" | "stderr:")
                && !line.starts_with("[output truncated:")
        })
        .map(|line| normalize_inline_separators(&redact_sensitive_text(line)))
}

fn search_card(
    state: &MissionControlState,
    id: TranscriptCardId,
    link: Option<TranscriptActivityLink>,
    body: &str,
    role: TranscriptCardRole,
    label: &str,
) -> TranscriptCard {
    let node = link
        .as_ref()
        .and_then(|link| state.nodes.get(&link.activity_id));
    let detail = node.and_then(|node| node.tool_detail.as_ref());
    let mut status = node
        .map(|node| transcript_status_from_activity(node.status))
        .or_else(|| detail.map(|detail| transcript_status_from_activity(detail.status)))
        .unwrap_or_else(|| status_from_tool_body(body));
    if status == TranscriptCardStatus::Failed
        && detail.is_some_and(|detail| detail.output.trim() == "prompt canceled")
    {
        status = TranscriptCardStatus::Canceled;
    }
    let timed_out = search_bool(detail, "timed_out") || search_bool(detail, "timeout");
    let rate_limited = search_bool(detail, "rate_limited") || search_bool(detail, "rate_limit");
    let truncated = search_bool(detail, "truncated");
    let count = search_usize(
        detail,
        if role == TranscriptCardRole::WebSearch {
            "total_results"
        } else {
            "results"
        },
    );
    let title = match status {
        TranscriptCardStatus::Success => count.map_or_else(
            || label.to_string(),
            |count| {
                format!(
                    "{label} • {count} {}{}",
                    plural(count, "result", "results"),
                    if truncated { " returned" } else { "" }
                )
            },
        ),
        TranscriptCardStatus::Failed if timed_out => format!("{label} • timed out"),
        TranscriptCardStatus::Failed if rate_limited => format!("{label} • rate limited"),
        TranscriptCardStatus::Canceled => format!("{label} • canceled"),
        _ => label.to_string(),
    };
    let mut lines = if role == TranscriptCardRole::WebSearch {
        detail
            .and_then(|detail| detail.params.get("queries"))
            .and_then(serde_json::Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(serde_json::Value::as_str)
            .map(search_quoted)
            .collect::<Vec<_>>()
    } else {
        detail
            .and_then(|detail| detail.params.get("query"))
            .and_then(serde_json::Value::as_str)
            .map(search_quoted)
            .into_iter()
            .collect()
    };
    match status {
        TranscriptCardStatus::Success => {
            let output = detail.map(|detail| detail.output.as_ref()).unwrap_or("");
            lines.extend(search_preview(output));
            if truncated {
                lines.push("… search incomplete".to_string());
            }
            if role == TranscriptCardRole::WebSearch {
                if timed_out {
                    lines.push("… some queries timed out".to_string());
                } else if rate_limited {
                    lines.push("… some queries rate limited".to_string());
                }
            }
        }
        TranscriptCardStatus::Failed if timed_out => lines.push("search timed out".to_string()),
        TranscriptCardStatus::Failed if rate_limited => {
            lines.push("search rate limited".to_string())
        }
        TranscriptCardStatus::Failed => {
            let error = detail
                .and_then(|detail| first_non_empty_line(detail.output.as_ref()))
                .or_else(|| first_non_empty_line(body));
            lines.push(search_body_row(error.as_deref().unwrap_or("search failed")));
        }
        TranscriptCardStatus::Canceled => lines.push("canceled".to_string()),
        _ => {}
    }
    TranscriptCard {
        id,
        role,
        status,
        title,
        metadata: Vec::new(),
        body: lines.join("\n"),
        assistant_lines: Vec::new(),
        children: Vec::new(),
        subagent_card: None,
    }
}

fn search_body_row(value: &str) -> String {
    truncate_preview_line(
        &redact_sensitive_text(&transcript::sanitize_preview(value)),
        PREVIEW_LINE_MAX_DISPLAY_WIDTH,
    )
}

fn search_bool(detail: Option<&crate::output::ToolActivityDetail>, key: &str) -> bool {
    detail
        .and_then(|detail| detail.metadata.get(key))
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false)
}

fn search_usize(detail: Option<&crate::output::ToolActivityDetail>, key: &str) -> Option<usize> {
    detail
        .and_then(|detail| detail.metadata.get(key))
        .and_then(serde_json::Value::as_u64)
        .and_then(|value| usize::try_from(value).ok())
}

fn search_quoted(value: &str) -> String {
    let sanitized = redact_sensitive_text(&transcript::sanitize_preview(value));
    let quoted = serde_json::to_string(&sanitized).unwrap_or_else(|_| "\"query\"".to_string());
    truncate_preview_line(&quoted, PREVIEW_LINE_MAX_DISPLAY_WIDTH)
}

fn search_preview(output: &str) -> Vec<String> {
    let lines = output
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(search_body_row)
        .collect::<Vec<_>>();
    let mut preview = lines
        .iter()
        .take(TOOL_PREVIEW_LINES)
        .cloned()
        .collect::<Vec<_>>();
    if lines.len() > TOOL_PREVIEW_LINES {
        preview.push(format!("… preview limited to {TOOL_PREVIEW_LINES} lines"));
    }
    preview
}

fn grep_card(
    state: &MissionControlState,
    id: TranscriptCardId,
    link: Option<TranscriptActivityLink>,
    body: &str,
) -> TranscriptCard {
    let node = link
        .as_ref()
        .and_then(|link| state.nodes.get(&link.activity_id));
    let detail = node.and_then(|node| node.tool_detail.as_ref());
    let status = node
        .map(|node| transcript_status_from_activity(node.status))
        .or_else(|| detail.map(|detail| transcript_status_from_activity(detail.status)))
        .unwrap_or_else(|| status_from_tool_body(body));
    let timed_out = grep_bool(detail, "timed_out");
    let truncated = grep_bool(detail, "truncated");
    let matches = grep_usize(detail, "matches_returned");
    let title = match status {
        TranscriptCardStatus::Success if truncated => matches.map_or_else(
            || "Grep • results returned".to_string(),
            |count| {
                format!(
                    "Grep • {count} {} returned",
                    plural(count, "match", "matches")
                )
            },
        ),
        TranscriptCardStatus::Success => matches.map_or_else(
            || "Grep".to_string(),
            |count| format!("Grep • {count} {}", plural(count, "match", "matches")),
        ),
        TranscriptCardStatus::Failed if timed_out => "Grep • timed out".to_string(),
        TranscriptCardStatus::Canceled => "Grep • canceled".to_string(),
        _ => "Grep".to_string(),
    };
    let mut lines = Vec::new();
    if let Some(patterns) = grep_patterns(detail) {
        lines.push(grep_quoted_patterns(&patterns));
    }
    let scope = grep_param(detail, "path").unwrap_or(".");
    lines.push(format!("in {}", sanitized_single_line(scope)));
    match status {
        TranscriptCardStatus::Running => {}
        TranscriptCardStatus::Success => {
            if let Some(preview) = detail.map(|detail| grep_preview(detail.output.as_ref()))
                && !preview.is_empty()
            {
                lines.extend(preview.lines().map(str::to_string));
            }
            if truncated {
                lines.extend(grep_truncation_messages(detail));
            }
        }
        TranscriptCardStatus::Failed if timed_out => lines.push("search timed out".to_string()),
        TranscriptCardStatus::Failed => lines.push(
            detail
                .and_then(|detail| first_non_empty_line(detail.output.as_ref()))
                .or_else(|| node.and_then(|node| first_non_empty_line(&node.preview)))
                .unwrap_or_else(|| "grep failed".to_string()),
        ),
        TranscriptCardStatus::Canceled => lines.push("canceled".to_string()),
        TranscriptCardStatus::None => {}
    }
    TranscriptCard {
        id,
        role: TranscriptCardRole::Grep,
        status,
        title,
        metadata: Vec::new(),
        body: lines.join("\n"),
        assistant_lines: Vec::new(),
        children: Vec::new(),
        subagent_card: None,
    }
}

fn grep_patterns(detail: Option<&crate::output::ToolActivityDetail>) -> Option<Vec<&str>> {
    let detail = detail?;
    if let Some(patterns) = detail
        .params
        .get(crate::tools::contract::arg_key::PATTERNS)
        .and_then(serde_json::Value::as_array)
    {
        let patterns = patterns
            .iter()
            .filter_map(serde_json::Value::as_str)
            .filter(|pattern| !pattern.is_empty())
            .collect::<Vec<_>>();
        if !patterns.is_empty() {
            return Some(patterns);
        }
    }
    detail
        .params
        .get(crate::tools::contract::arg_key::PATTERN)
        .and_then(serde_json::Value::as_str)
        .filter(|pattern| !pattern.is_empty())
        .map(|pattern| vec![pattern])
}
fn grep_param<'a>(
    detail: Option<&'a crate::output::ToolActivityDetail>,
    key: &str,
) -> Option<&'a str> {
    detail?
        .params
        .get(key)
        .and_then(serde_json::Value::as_str)
        .filter(|value| !value.is_empty())
}

fn grep_bool(detail: Option<&crate::output::ToolActivityDetail>, key: &str) -> bool {
    detail
        .and_then(|detail| detail.metadata.get(key))
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false)
}

fn grep_usize(detail: Option<&crate::output::ToolActivityDetail>, key: &str) -> Option<usize> {
    detail?
        .metadata
        .get(key)?
        .as_u64()
        .and_then(|value| usize::try_from(value).ok())
}

fn plural<'a>(count: usize, singular: &'a str, plural: &'a str) -> &'a str {
    if count == 1 { singular } else { plural }
}
fn plural_u64<'a>(count: u64, singular: &'a str, plural: &'a str) -> &'a str {
    if count == 1 { singular } else { plural }
}

fn grep_quoted_pattern(text: &str) -> String {
    serde_json::to_string(&transcript::sanitize_preview(text))
        .unwrap_or_else(|_| "\"grep pattern\"".to_string())
}

fn grep_quoted_patterns(patterns: &[&str]) -> String {
    if patterns.len() == 1 {
        return grep_quoted_pattern(patterns[0]);
    }
    let quoted = patterns
        .iter()
        .map(|pattern| grep_quoted_pattern(pattern))
        .collect::<Vec<_>>();
    format!("[{}]", quoted.join(", "))
}

fn sanitized_single_line(text: &str) -> String {
    transcript::sanitize_preview(text)
        .chars()
        .flat_map(|character| match character {
            '\n' | '\r' => "\\n".chars().collect::<Vec<_>>(),
            '\t' => "\\t".chars().collect::<Vec<_>>(),
            character => vec![character],
        })
        .collect()
}

fn grep_preview(output: &str) -> String {
    let sanitized = transcript::sanitize_preview(output.trim_end_matches('\n'));
    let mut lines = sanitized.lines();
    let mut preview = lines
        .by_ref()
        .take(TOOL_PREVIEW_LINES)
        .map(|line| truncate_preview_line(line, PREVIEW_LINE_MAX_DISPLAY_WIDTH))
        .collect::<Vec<_>>();
    if lines.next().is_some() {
        preview.push(format!("… preview limited to {TOOL_PREVIEW_LINES} lines"));
    }
    preview.join("\n")
}

fn grep_truncation_messages(detail: Option<&crate::output::ToolActivityDetail>) -> Vec<String> {
    let mut messages = Vec::new();
    if let Some(reasons) = detail
        .and_then(|detail| detail.metadata.get("truncation_reasons"))
        .and_then(serde_json::Value::as_array)
    {
        for reason in reasons.iter().filter_map(serde_json::Value::as_str) {
            let message = match reason {
                "matches" => "… more matches may exist",
                "file_bytes" => "… search incomplete: file size limit",
                "scan_bytes" => "… search incomplete: scan byte limit",
                "file_limit" => "… search incomplete: file limit",
                "read_errors" => "… search incomplete: unreadable files skipped",
                "walk_errors" => "… search incomplete: workspace walk errors or omissions",
                "per_file" => "… search limited to 5 matches per file",
                "deadline" => "… search timed out",
                "output_bytes" => "… output limited to 65,536 bytes",
                _ => continue,
            };
            if !messages.iter().any(|existing| existing == message) {
                messages.push(message.to_string());
            }
        }
    }
    if !messages.is_empty() {
        return messages;
    }

    if grep_bool(detail, "match_limit_reached") {
        messages.push("… more matches may exist".to_string());
    }
    if grep_bool(detail, "byte_limit_reached") {
        messages.push("… search incomplete: file size limit".to_string());
    }
    if grep_bool(detail, "scan_byte_limit_reached") {
        messages.push("… search incomplete: scan byte limit".to_string());
    }
    if grep_bool(detail, "file_limit_reached") {
        messages.push("… search incomplete: file limit".to_string());
    }
    if grep_usize(detail, "read_errors_skipped").is_some_and(|count| count > 0) {
        messages.push("… search incomplete: unreadable files skipped".to_string());
    }
    if grep_usize(detail, "walk_errors").is_some_and(|count| count > 0)
        || grep_usize(detail, "walk_entries_omitted").is_some_and(|count| count > 0)
    {
        messages.push("… search incomplete: workspace walk errors or omissions".to_string());
    }
    if grep_bool(detail, "per_file_limit_reached") {
        messages.push("… search limited to 5 matches per file".to_string());
    }
    if grep_bool(detail, "output_byte_limit_reached")
        || grep_usize(detail, "context_lines_omitted").is_some_and(|count| count > 0)
    {
        messages.push("… output limited to 65,536 bytes".to_string());
    }
    if !messages.is_empty() {
        return messages;
    }

    vec![match detail
        .and_then(|detail| detail.metadata.get("limit_reason"))
        .and_then(serde_json::Value::as_str)
    {
        Some("matches") => "… more matches may exist".to_string(),
        Some("file_bytes") => "… search incomplete: file size limit".to_string(),
        Some("scan_bytes") => "… search incomplete: scan byte limit".to_string(),
        Some("file_limit") => "… search incomplete: file limit".to_string(),
        Some("read_errors") => "… search incomplete: unreadable files skipped".to_string(),
        Some("walk_errors") => {
            "… search incomplete: workspace walk errors or omissions".to_string()
        }
        Some("per_file") => "… search limited to 5 matches per file".to_string(),
        Some("deadline") => "… search timed out".to_string(),
        Some("output_bytes") => "… output limited to 65,536 bytes".to_string(),
        _ => "… search incomplete".to_string(),
    }]
}

fn ast_grep_card(
    state: &MissionControlState,
    id: TranscriptCardId,
    link: Option<TranscriptActivityLink>,
    body: &str,
) -> TranscriptCard {
    use crate::tools::contract::{arg_key, metadata_key};
    let node = link
        .as_ref()
        .and_then(|link| state.nodes.get(&link.activity_id));
    let detail = node.and_then(|node| node.tool_detail.as_ref());
    let mut status = node
        .map(|node| transcript_status_from_activity(node.status))
        .or_else(|| detail.map(|detail| transcript_status_from_activity(detail.status)))
        .unwrap_or_else(|| status_from_tool_body(body));
    let timed_out = grep_bool(detail, metadata_key::TIMED_OUT);
    if status == TranscriptCardStatus::Failed
        && detail.is_some_and(|detail| detail.output.trim() == "prompt canceled")
    {
        status = TranscriptCardStatus::Canceled;
    }
    if timed_out && status != TranscriptCardStatus::Canceled {
        status = TranscriptCardStatus::Failed;
    }
    let param = |key: &str| {
        detail
            .and_then(|detail| detail.params.get(key))
            .and_then(serde_json::Value::as_str)
            .filter(|value| !value.trim().is_empty())
    };
    let pattern = param(arg_key::PATTERN);
    let path = param(arg_key::PATH)
        .or_else(|| {
            detail
                .and_then(|detail| detail.metadata.get(metadata_key::PATH))
                .and_then(serde_json::Value::as_str)
                .filter(|value| !value.trim().is_empty())
        })
        .unwrap_or(".");
    let language = param(arg_key::LANGUAGE).or_else(|| {
        detail
            .and_then(|detail| detail.metadata.get(metadata_key::LANGUAGE))
            .and_then(serde_json::Value::as_str)
    });
    let rewrite = param(arg_key::REWRITE);
    let limit = detail
        .and_then(|detail| detail.params.get(arg_key::LIMIT))
        .and_then(serde_json::Value::as_u64)
        .and_then(|n| usize::try_from(n).ok());
    let matches = grep_usize(detail, "matches_returned");
    let truncated = grep_bool(detail, metadata_key::TRUNCATED);
    let output_truncated = grep_bool(detail, metadata_key::STDOUT_TRUNCATED)
        || grep_bool(detail, metadata_key::STDERR_TRUNCATED);
    let title = match status {
        TranscriptCardStatus::Success if truncated => matches.map_or_else(
            || "AST Grep".into(),
            |n| format!("AST Grep • {n} {} returned", plural(n, "match", "matches")),
        ),
        TranscriptCardStatus::Success => matches.map_or_else(
            || "AST Grep".into(),
            |n| format!("AST Grep • {n} {}", plural(n, "match", "matches")),
        ),
        TranscriptCardStatus::Failed if timed_out => "AST Grep • timed out".into(),
        TranscriptCardStatus::Canceled => "AST Grep • canceled".into(),
        _ => "AST Grep".into(),
    };
    let mut lines = Vec::new();
    if let Some(pattern) = pattern {
        lines.push(ast_grep_bounded(&ast_grep_quoted(pattern)));
    }
    lines.push(ast_grep_bounded(&format!(
        "in {}",
        sanitized_single_line(path)
    )));
    if let Some(language) = language {
        lines.push(ast_grep_bounded(&format!(
            "language {}",
            sanitized_single_line(language)
        )));
    }
    if let Some(rewrite) = rewrite {
        lines.push(ast_grep_bounded(&format!(
            "rewrite {}",
            ast_grep_quoted(rewrite)
        )));
    }
    if let Some(limit) = limit {
        lines.push(format!("limit {limit}"));
    }
    match status {
        TranscriptCardStatus::Success => {
            let output = detail.map(|detail| detail.output.as_ref()).unwrap_or("");
            let rows = output
                .lines()
                .filter(|line| !line.trim().is_empty())
                .map(ast_grep_bounded)
                .collect::<Vec<_>>();
            lines.extend(rows.iter().take(TOOL_PREVIEW_LINES).cloned());
            if rows.len() > TOOL_PREVIEW_LINES {
                lines.push(format!("… preview limited to {TOOL_PREVIEW_LINES} lines"));
            }
            if output_truncated {
                lines.push("… output truncated".into());
            } else if truncated {
                lines.push("… search incomplete".into());
            }
        }
        TranscriptCardStatus::Failed if timed_out => lines.push("search timed out".into()),
        TranscriptCardStatus::Failed => lines.push(
            detail
                .and_then(|d| d.metadata.get(metadata_key::CLEANUP_WARNING))
                .and_then(serde_json::Value::as_str)
                .and_then(ast_grep_first_line)
                .or_else(|| detail.and_then(|d| ast_grep_first_line(d.output.as_ref())))
                .or_else(|| ast_grep_first_line(body))
                .unwrap_or_else(|| "ast-grep failed".into()),
        ),
        TranscriptCardStatus::Canceled => lines.push("Canceled before completion".into()),
        _ => {}
    }
    TranscriptCard {
        id,
        role: TranscriptCardRole::AstGrep,
        status,
        title,
        metadata: Vec::new(),
        body: lines.join("\n"),
        assistant_lines: Vec::new(),
        children: Vec::new(),
        subagent_card: None,
    }
}

fn ast_grep_quoted(text: &str) -> String {
    serde_json::to_string(&redact_sensitive_text(&transcript::sanitize_preview(text)))
        .unwrap_or_else(|_| "\"ast-grep value\"".into())
}
fn ast_grep_bounded(text: &str) -> String {
    truncate_preview_line(
        &redact_sensitive_text(&transcript::sanitize_preview(text)),
        PREVIEW_LINE_MAX_DISPLAY_WIDTH,
    )
}
fn ast_grep_first_line(text: &str) -> Option<String> {
    text.lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(ast_grep_bounded)
}
fn list_files_card(
    state: &MissionControlState,
    id: TranscriptCardId,
    link: Option<TranscriptActivityLink>,
    body: &str,
) -> TranscriptCard {
    use crate::tools::contract::{arg_key, metadata_key};
    let node = link
        .as_ref()
        .and_then(|link| state.nodes.get(&link.activity_id));
    let detail = node.and_then(|node| node.tool_detail.as_ref());
    let mut status = node
        .map(|node| transcript_status_from_activity(node.status))
        .or_else(|| detail.map(|detail| transcript_status_from_activity(detail.status)))
        .unwrap_or_else(|| status_from_tool_body(body));
    if status == TranscriptCardStatus::Failed && tool_was_canceled(detail) {
        status = TranscriptCardStatus::Canceled;
    }
    let metadata = detail.map(|detail| &detail.metadata);
    let params = detail.map(|detail| &detail.params);
    let path = if status == TranscriptCardStatus::Success {
        metadata
            .and_then(|value| value.get(metadata_key::PATH))
            .and_then(serde_json::Value::as_str)
            .or_else(|| {
                params
                    .and_then(|value| value.get(arg_key::PATH))
                    .and_then(serde_json::Value::as_str)
            })
    } else {
        params
            .and_then(|value| value.get(arg_key::PATH))
            .and_then(serde_json::Value::as_str)
            .or_else(|| {
                metadata
                    .and_then(|value| value.get(metadata_key::PATH))
                    .and_then(serde_json::Value::as_str)
            })
    }
    .unwrap_or(".");
    let path = truncate_preview_line(&sanitized_single_line(path), PREVIEW_LINE_MAX_DISPLAY_WIDTH);
    let files = list_files_count(metadata, metadata_key::FILES);
    let directories = list_files_count(metadata, metadata_key::DIRECTORIES);
    let include_directories = params
        .and_then(|value| value.get(arg_key::INCLUDE_DIRECTORIES))
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false);
    let includes_directories = include_directories || directories.is_some_and(|count| count > 0);
    let truncated = metadata
        .and_then(|value| value.get(metadata_key::TRUNCATED))
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false);
    let returned = files
        .zip(directories)
        .map(|(files, directories)| files.saturating_add(directories));
    let title = match status {
        TranscriptCardStatus::Success if truncated => returned.map_or_else(
            || "List Files • entries returned".to_string(),
            |returned| format!("List Files • {returned} entries returned"),
        ),
        TranscriptCardStatus::Success if includes_directories => returned.map_or_else(
            || "List Files".to_string(),
            |returned| format!("List Files • {returned} entries"),
        ),
        TranscriptCardStatus::Success => files.map_or_else(
            || "List Files".to_string(),
            |files| format!("List Files • {files} {}", plural(files, "file", "files")),
        ),
        TranscriptCardStatus::Canceled => "List Files • canceled".to_string(),
        _ => "List Files".to_string(),
    };
    let mut lines = vec![path];
    match status {
        TranscriptCardStatus::Running => {
            if include_directories {
                lines.push("include directories".to_string());
            }
        }
        TranscriptCardStatus::Success => {
            let output_lines = detail
                .map(|detail| {
                    detail
                        .output
                        .lines()
                        .filter(|line| !line.is_empty())
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            lines.extend(output_lines.iter().take(TOOL_PREVIEW_LINES).map(|line| {
                truncate_preview_line(&sanitized_single_line(line), PREVIEW_LINE_MAX_DISPLAY_WIDTH)
            }));
            if output_lines.len() > TOOL_PREVIEW_LINES {
                lines.push(format!("… preview limited to {TOOL_PREVIEW_LINES} lines"));
            }
            if truncated {
                lines.push("… output capped at 1000 entries".to_string());
            }
            if output_lines.is_empty() && returned == Some(0) {
                lines.push("0 entries".to_string());
            }
        }
        TranscriptCardStatus::Failed => lines.push(bounded_error_line(
            detail.map_or(body, |detail| detail.output.as_ref()),
        )),
        TranscriptCardStatus::Canceled => lines.push("Canceled before completion".to_string()),
        TranscriptCardStatus::None => {}
    }
    TranscriptCard {
        id,
        role: TranscriptCardRole::ListFiles,
        status,
        title,
        metadata: Vec::new(),
        body: lines.join("\n"),
        assistant_lines: Vec::new(),
        children: Vec::new(),
        subagent_card: None,
    }
}

fn repo_map_card(
    state: &MissionControlState,
    id: TranscriptCardId,
    link: Option<TranscriptActivityLink>,
    body: &str,
) -> TranscriptCard {
    use crate::tools::contract::{arg_key, metadata_key};
    fn repo_map_str(value: Option<&serde_json::Value>) -> Option<&str> {
        value
            .and_then(serde_json::Value::as_str)
            .filter(|value| !value.is_empty())
    }
    let node = link
        .as_ref()
        .and_then(|link| state.nodes.get(&link.activity_id));
    let detail = node.and_then(|node| node.tool_detail.as_ref());
    let mut status = node
        .map(|node| transcript_status_from_activity(node.status))
        .or_else(|| detail.map(|detail| transcript_status_from_activity(detail.status)))
        .unwrap_or_else(|| status_from_tool_body(body));
    if status == TranscriptCardStatus::Failed
        && detail.is_some_and(|detail| detail.output.trim() == "prompt canceled")
    {
        status = TranscriptCardStatus::Canceled;
    }
    let metadata = detail.map(|detail| &detail.metadata);
    let params = detail.map(|detail| &detail.params);
    let path = if status == TranscriptCardStatus::Success {
        repo_map_str(metadata.and_then(|v| v.get(metadata_key::PATH)))
            .or_else(|| repo_map_str(params.and_then(|v| v.get(arg_key::PATH))))
    } else {
        repo_map_str(params.and_then(|v| v.get(arg_key::PATH)))
            .or_else(|| repo_map_str(metadata.and_then(|v| v.get(metadata_key::PATH))))
    }
    .unwrap_or(".");
    let path = sanitized_single_line(path);
    let query = repo_map_str(params.and_then(|v| v.get(arg_key::QUERY)))
        .or_else(|| repo_map_str(metadata.and_then(|v| v.get(metadata_key::QUERY))));
    let budget = if status == TranscriptCardStatus::Success {
        metadata
            .and_then(|v| v.get(metadata_key::MAX_TOKENS))
            .and_then(serde_json::Value::as_u64)
            .or_else(|| {
                params
                    .and_then(|v| v.get(arg_key::MAX_TOKENS))
                    .and_then(serde_json::Value::as_u64)
            })
    } else {
        params
            .and_then(|v| v.get(arg_key::MAX_TOKENS))
            .and_then(serde_json::Value::as_u64)
            .or_else(|| {
                metadata
                    .and_then(|v| v.get(metadata_key::MAX_TOKENS))
                    .and_then(serde_json::Value::as_u64)
            })
    };
    let mut lines = vec![truncate_preview_line(
        &format!("in {path}"),
        PREVIEW_LINE_MAX_DISPLAY_WIDTH,
    )];
    if let Some(query) = query {
        let query = serde_json::to_string(&transcript::sanitize_preview(query))
            .unwrap_or_else(|_| "\"query\"".to_string());
        lines.push(truncate_preview_line(
            &format!("query {query}"),
            PREVIEW_LINE_MAX_DISPLAY_WIDTH,
        ));
    }
    if let Some(budget) = budget {
        lines.push(truncate_preview_line(
            &format!("{budget} token budget"),
            PREVIEW_LINE_MAX_DISPLAY_WIDTH,
        ));
    }
    match status {
        TranscriptCardStatus::Success => {
            let stats = [
                (metadata_key::FILES_SCANNED, "scanned", "scanned"),
                (metadata_key::FILES_PARSED, "parsed", "parsed"),
                (metadata_key::SYMBOLS, "symbol", "symbols"),
                (metadata_key::REFERENCES, "reference", "references"),
            ];
            let parts = stats
                .iter()
                .filter_map(|(key, label, singular)| {
                    metadata
                        .and_then(|v| v.get(*key))
                        .and_then(serde_json::Value::as_u64)
                        .map(|n| format!("{n} {}", plural_u64(n, label, singular)))
                })
                .collect::<Vec<_>>();
            if !parts.is_empty() {
                lines.push(truncate_preview_line(
                    &parts.join(" · "),
                    PREVIEW_LINE_MAX_DISPLAY_WIDTH,
                ));
            }
            if let Some(languages) = metadata
                .and_then(|v| v.get(metadata_key::LANGUAGES))
                .and_then(serde_json::Value::as_array)
            {
                let languages = languages
                    .iter()
                    .filter_map(serde_json::Value::as_str)
                    .map(sanitized_single_line)
                    .filter(|v| !v.is_empty())
                    .collect::<Vec<_>>();
                if !languages.is_empty() {
                    lines.push(truncate_preview_line(
                        &format!("languages {}", languages.join(", ")),
                        PREVIEW_LINE_MAX_DISPLAY_WIDTH,
                    ));
                }
            }
            let output = detail.map(|d| d.output.as_ref()).unwrap_or("");
            let output_lines = output
                .lines()
                .map(|line| {
                    truncate_preview_line(
                        &sanitized_single_line(line),
                        PREVIEW_LINE_MAX_DISPLAY_WIDTH,
                    )
                })
                .collect::<Vec<_>>();
            lines.extend(output_lines.iter().take(TOOL_PREVIEW_LINES).cloned());
            if output_lines.len() > TOOL_PREVIEW_LINES {
                lines.push(format!("… preview limited to {TOOL_PREVIEW_LINES} lines"));
            }
            if metadata
                .and_then(|v| v.get(metadata_key::TRUNCATED))
                .and_then(serde_json::Value::as_bool)
                == Some(true)
            {
                lines.push(
                    match metadata
                        .and_then(|v| v.get(metadata_key::LIMIT_REASON))
                        .and_then(serde_json::Value::as_str)
                    {
                        Some("file_count") => "… map incomplete: file count limit",
                        Some("output_bytes") => "… map incomplete: output limit",
                        _ => "… map incomplete",
                    }
                    .to_string(),
                );
            }
        }
        TranscriptCardStatus::Failed => lines.push(bounded_error_line(
            detail.map_or(body, |detail| detail.output.as_ref()),
        )),
        TranscriptCardStatus::Canceled => lines.push("Canceled before completion".to_string()),
        _ => {}
    }
    let title = if status == TranscriptCardStatus::Canceled {
        "Repo Map • canceled"
    } else {
        "Repo Map"
    };
    TranscriptCard {
        id,
        role: TranscriptCardRole::RepoMap,
        status,
        title: title.to_string(),
        metadata: Vec::new(),
        body: lines.join("\n"),
        assistant_lines: Vec::new(),
        children: Vec::new(),
        subagent_card: None,
    }
}

fn list_files_count(metadata: Option<&serde_json::Value>, key: &str) -> Option<usize> {
    metadata
        .and_then(|value| value.get(key))
        .and_then(serde_json::Value::as_u64)
        .and_then(|value| usize::try_from(value).ok())
}

fn find_card(
    state: &MissionControlState,
    id: TranscriptCardId,
    link: Option<TranscriptActivityLink>,
    body: &str,
) -> TranscriptCard {
    const DEFAULT_LIMIT: usize = 50;
    let node = link
        .as_ref()
        .and_then(|link| state.nodes.get(&link.activity_id));
    let detail = node.and_then(|node| node.tool_detail.as_ref());
    let status = node
        .map(|node| transcript_status_from_activity(node.status))
        .or_else(|| detail.map(|detail| transcript_status_from_activity(detail.status)))
        .unwrap_or_else(|| status_from_tool_body(body));
    let query = find_metadata_str(detail, "query")
        .or_else(|| find_param(detail, "query"))
        .unwrap_or("");
    let path = find_param(detail, "path").unwrap_or(".");
    let kind = find_param(detail, "kind").unwrap_or("files");
    let offset = find_param_usize(detail, "offset").unwrap_or(0);
    let limit = find_param_usize(detail, "limit").unwrap_or(DEFAULT_LIMIT);
    let returned = find_usize(detail, "matches_returned")
        .or_else(|| detail.map(|detail| find_output_paths(detail.output.as_ref()).len()))
        .unwrap_or(0);
    let total = find_usize(detail, "total_matched");
    let incomplete = find_bool(detail, "truncated")
        || offset != 0
        || total.is_some_and(|total| returned != total);
    let title = match status {
        TranscriptCardStatus::Success => format!(
            "Find • {returned} {}{}",
            plural(returned, "path", "paths"),
            if incomplete { " returned" } else { "" }
        ),
        TranscriptCardStatus::Canceled => "Find • canceled".to_string(),
        _ => "Find".to_string(),
    };
    let mut lines = vec![
        find_quoted(query),
        format!("{} in {}", find_kind(kind), sanitized_single_line(path)),
    ];
    if offset != 0 || limit != DEFAULT_LIMIT {
        lines.push(format!("offset {offset} · limit {limit}"));
    }
    match status {
        TranscriptCardStatus::Running => {}
        TranscriptCardStatus::Success => {
            let paths = detail
                .map(|detail| find_output_paths(detail.output.as_ref()))
                .unwrap_or_default();
            lines.extend(paths.iter().take(TOOL_PREVIEW_LINES).cloned());
            if paths.len() > TOOL_PREVIEW_LINES {
                lines.push(format!("… preview limited to {TOOL_PREVIEW_LINES} paths"));
            }
            if incomplete {
                if let Some(total) = total {
                    if returned == 0 || offset >= total {
                        lines.push(format!("… showing 0 of {total} paths"));
                    } else {
                        let start = offset.saturating_add(1);
                        let end = offset.saturating_add(returned).min(total);
                        lines.push(format!("… showing {start}–{end} of {total} paths"));
                    }
                } else {
                    lines.push("… more paths may exist".to_string());
                }
            }
            if detail
                .and_then(|detail| detail.metadata.get("index_ready"))
                .and_then(serde_json::Value::as_bool)
                == Some(false)
            {
                lines.push("… index not ready; results may be incomplete".to_string());
            }
        }
        TranscriptCardStatus::Failed => lines.push(
            detail
                .and_then(|detail| find_first_non_empty_line(detail.output.as_ref()))
                .or_else(|| node.and_then(|node| find_first_non_empty_line(&node.preview)))
                .unwrap_or_else(|| "find failed".to_string()),
        ),
        TranscriptCardStatus::Canceled => lines.push("canceled".to_string()),
        TranscriptCardStatus::None => {}
    }
    TranscriptCard {
        id,
        role: TranscriptCardRole::Find,
        status,
        title,
        metadata: Vec::new(),
        body: lines.join("\n"),
        assistant_lines: Vec::new(),
        children: Vec::new(),
        subagent_card: None,
    }
}

fn find_param<'a>(
    detail: Option<&'a crate::output::ToolActivityDetail>,
    key: &str,
) -> Option<&'a str> {
    detail?
        .params
        .get(key)?
        .as_str()
        .filter(|value| !value.is_empty())
}
fn find_metadata_str<'a>(
    detail: Option<&'a crate::output::ToolActivityDetail>,
    key: &str,
) -> Option<&'a str> {
    detail?
        .metadata
        .get(key)?
        .as_str()
        .filter(|value| !value.is_empty())
}

fn find_param_usize(
    detail: Option<&crate::output::ToolActivityDetail>,
    key: &str,
) -> Option<usize> {
    detail
        .and_then(|detail| detail.params.get(key))
        .and_then(serde_json::Value::as_u64)
        .and_then(|value| usize::try_from(value).ok())
        .or_else(|| find_usize(detail, key))
}
fn find_usize(detail: Option<&crate::output::ToolActivityDetail>, key: &str) -> Option<usize> {
    detail?
        .metadata
        .get(key)?
        .as_u64()
        .and_then(|value| usize::try_from(value).ok())
}
fn find_bool(detail: Option<&crate::output::ToolActivityDetail>, key: &str) -> bool {
    detail
        .and_then(|detail| detail.metadata.get(key))
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false)
}
fn find_kind(kind: &str) -> &'static str {
    match kind {
        "directories" | "dirs" => "directories",
        "mixed" | "both" | "files_and_directories" => "files and directories",
        _ => "files",
    }
}
fn find_quoted(query: &str) -> String {
    serde_json::to_string(&transcript::sanitize_preview(query))
        .unwrap_or_else(|_| "\"find query\"".to_string())
}
fn find_output_paths(output: &str) -> Vec<String> {
    output
        .lines()
        .filter(|line| !line.is_empty())
        .map(|line| {
            let safe = sanitized_single_line(line);
            truncate_preview_line(&safe, PREVIEW_LINE_MAX_DISPLAY_WIDTH)
        })
        .collect()
}

fn find_first_non_empty_line(text: &str) -> Option<String> {
    transcript::sanitize_preview(text)
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(normalize_inline_separators)
}

fn tool_card(
    state: &MissionControlState,
    id: TranscriptCardId,
    link: Option<TranscriptActivityLink>,
    body: &str,
) -> TranscriptCard {
    let activity = link
        .as_ref()
        .and_then(|link| state.nodes.get(&link.activity_id).map(|node| (link, node)));
    let role = if link
        .as_ref()
        .is_some_and(|link| link.tool_name == "subagents")
        || body.contains("subagents")
    {
        TranscriptCardRole::SubagentBatch
    } else {
        TranscriptCardRole::Tool
    };
    let bash_mode_response = is_bash_mode_response_card(state, id.entry_index, link.as_ref());
    let title = if bash_mode_response {
        BASH_MODE_RESPONSE_TITLE.to_string()
    } else {
        tool_title(
            link.as_ref().map(|link| link.tool_name.as_str()),
            activity.map(|(_, node)| node.metadata.label.as_str()),
            role,
            body,
        )
    };
    let mut status = status_from_tool_body(body);
    let metadata = Vec::new();
    let mut preview = String::new();
    let children = if role == TranscriptCardRole::SubagentBatch {
        let normalized =
            normalize_inline_separators(&transcript::sanitize_preview(body.trim_end_matches('\n')));
        subagent_children(
            state,
            link.as_ref().map(|link| &link.activity_id),
            &normalized,
        )
    } else {
        Vec::new()
    };
    if let Some((_, node)) = activity {
        status = transcript_status_from_activity(node.status);
        // Subagent card panel: aggregate progress lives in `subagent_card`, per-agent intent in
        // `children`. The raw tool-output metadata/preview is dropped for
        // SubagentBatch; Tool cards keep their preview but never carry a
        // metadata line (unchanged behavior).
        preview = if bash_mode_response {
            full_activity_preview(&node.preview)
        } else if role != TranscriptCardRole::SubagentBatch {
            bounded_lines(&node.preview, TOOL_PREVIEW_LINES)
        } else {
            String::new()
        };
    }
    let body =
        normalize_inline_separators(&transcript::sanitize_preview(body.trim_end_matches('\n')));
    if preview.is_empty() && role != TranscriptCardRole::SubagentBatch {
        preview = body.clone();
    }
    let subagent_card = if role == TranscriptCardRole::SubagentBatch {
        Some(subagent_card_summary_from_children(
            state,
            link.as_ref().map(|link| &link.activity_id),
            &children,
            activity.map(|(_, node)| node),
        ))
    } else {
        None
    };
    TranscriptCard {
        id,
        role,
        status,
        title: transcript::sanitize_preview(&title),
        metadata,
        body: preview,
        assistant_lines: Vec::new(),
        children,
        subagent_card,
    }
}

fn is_bash_mode_response_card(
    state: &MissionControlState,
    entry_index: usize,
    link: Option<&TranscriptActivityLink>,
) -> bool {
    link.is_some_and(|link| matches!(link.tool_name.as_str(), "bash" | "shell"))
        && entry_index
            .checked_sub(1)
            .and_then(|index| state.transcript.get(index))
            .and_then(|entry| transcript::transcript_entry_parts(entry))
            .is_some_and(|(_, kind, _)| kind == "bash")
}

fn full_activity_preview(text: &str) -> String {
    redact_sensitive_text(text.trim_end_matches('\n'))
}

fn tool_title(
    linked_tool_name: Option<&str>,
    activity_label: Option<&str>,
    role: TranscriptCardRole,
    body: &str,
) -> String {
    linked_tool_name
        .and_then(nonempty_trimmed)
        .or_else(|| tool_name_from_status_body(body))
        .or_else(|| activity_label.and_then(tool_name_from_activity_label))
        .map(str::to_string)
        .unwrap_or_else(|| {
            if role == TranscriptCardRole::SubagentBatch {
                "subagents".to_string()
            } else {
                "Tool".to_string()
            }
        })
}

fn nonempty_trimmed(text: &str) -> Option<&str> {
    let trimmed = text.trim();
    (!trimmed.is_empty()).then_some(trimmed)
}

fn tool_name_from_status_body(body: &str) -> Option<&str> {
    let mut text = body.trim_start();
    let marks = ['✓', '✗', '●', '⟳', '○', '⊘'];
    if let Some(mark) = text.chars().next().filter(|mark| marks.contains(mark)) {
        text = text[mark.len_utf8()..].trim_start();
    }
    tool_name_from_activity_label(text)
}

fn tool_name_from_activity_label(label: &str) -> Option<&str> {
    let first_segment = label.split([INLINE_SEPARATOR_CHAR, '·']).next()?.trim();
    first_segment
        .split_whitespace()
        .next()
        .and_then(nonempty_trimmed)
}

fn subagent_children(
    state: &MissionControlState,
    activity_id: Option<&ActivityId>,
    body: &str,
) -> Vec<TranscriptCardChild> {
    let from_activity = activity_id
        .and_then(|id| state.children.get(id))
        .map(|children| {
            children
                .iter()
                .filter_map(|child_id| {
                    let node = state.nodes.get(child_id)?;
                    let label = normalize_inline_separators(&node.metadata.label);
                    let (task_id, intent) = parse_subagent_intent(&label);
                    let identity = identity_from_fields(&node.metadata.fields);
                    let agent = agent_from_fields(&node.metadata.fields);
                    let model_line = model_line_from_fields(&node.metadata.fields);
                    let status = subagent_card_status_from_activity(node.status);
                    let body = if status == TranscriptCardStatus::Failed {
                        first_non_empty_line(&node.preview).unwrap_or_default()
                    } else {
                        String::new()
                    };
                    let live_tail = task_live_tail(state, child_id);
                    Some(TranscriptCardChild {
                        label,
                        status,
                        metadata: Vec::new(),
                        body,
                        task_id,
                        intent,
                        identity,
                        agent,
                        model_line,
                        live_tail,
                        activity_id: Some(child_id.clone()),
                        update_sequence: node.update_sequence,
                    })
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    if !from_activity.is_empty() {
        return from_activity;
    }

    body.lines()
        .filter_map(|line| {
            let trimmed = line.trim();
            let rest = trimmed
                .strip_prefix("├─ ")
                .or_else(|| trimmed.strip_prefix("└─ "))?;
            let (label, status) = rsplit_once_inline_separator(rest)
                .map(|(label, status)| (label, subagent_card_status_from_text(status)))
                .unwrap_or((rest, TranscriptCardStatus::None));
            let sanitized = transcript::sanitize_preview(label);
            let (task_id, intent) = parse_subagent_intent(&sanitized);
            Some(TranscriptCardChild {
                label: sanitized,
                status,
                metadata: Vec::new(),
                body: String::new(),
                task_id,
                intent,
                identity: None,
                agent: None,
                model_line: None,
                live_tail: Vec::new(),
                activity_id: None,
                update_sequence: 0,
            })
        })
        .collect()
}

/// Splits a subagent activity label into `(task_id, intent)`, dropping
/// `depth N` plumbing. Handles two shapes:
///  - `"g1 • depth 2 • implement the card"` (inline-separator) -> ("g1", "implement the card")
///  - `"g1 inspect"` (whitespace, fallback path) -> ("g1", "inspect")
///
/// Falls back to `("", full_label)` when the label doesn't match the shape.
fn parse_subagent_intent(label: &str) -> (String, String) {
    let (task_id, rest) = extract_task_id(label);
    if task_id.is_empty() {
        return (String::new(), label.trim().to_string());
    }
    let intent = rest
        .split([INLINE_SEPARATOR_CHAR, '·'])
        .map(str::trim)
        .filter(|segment| !segment.is_empty() && !segment.starts_with("depth"))
        .collect::<Vec<_>>()
        .join(" • ");
    (task_id, intent)
}

/// Pulls a leading `gN` task id off the label, returning `(task_id, rest)`.
/// Handles both `"gN • ..."` (separator) and `"gN ..."` (whitespace) shapes.
fn extract_task_id(label: &str) -> (String, &str) {
    let trimmed = label.trim();
    let Some(rest_after_g) = trimmed.strip_prefix('g') else {
        return (String::new(), trimmed);
    };
    let digits_end = rest_after_g
        .bytes()
        .position(|byte| !byte.is_ascii_digit())
        .unwrap_or(rest_after_g.len());
    if digits_end == 0 {
        return (String::new(), trimmed);
    }
    let task_id = format!("g{}", &rest_after_g[..digits_end]);
    let remainder = rest_after_g[digits_end..].trim_start_matches(['•', '·', ' ', '\t']);
    (task_id, remainder)
}

fn metadata_field_from_fields(fields: &[(String, String)], key: &str) -> Option<String> {
    fields.iter().find_map(|(field, value)| {
        if field != key {
            return None;
        }
        let value = value.trim();
        (!value.is_empty()).then(|| sanitized_single_line(value))
    })
}

fn identity_from_fields(fields: &[(String, String)]) -> Option<String> {
    metadata_field_from_fields(fields, "identity")
}

fn agent_from_fields(fields: &[(String, String)]) -> Option<String> {
    metadata_field_from_fields(fields, "agent")
}

fn model_line_from_fields(fields: &[(String, String)]) -> Option<String> {
    let provider = metadata_field_from_fields(fields, "provider")?;
    let model = metadata_field_from_fields(fields, "model")?;
    let reasoning =
        metadata_field_from_fields(fields, "reasoning").unwrap_or_else(|| "default".to_string());
    Some(format!("{provider}/{model}({reasoning})"))
}

/// Returns the first non-empty, trimmed line of a preview block, redacted.
/// Used to surface a one-line failure reason for failed subagent children.
fn first_non_empty_line(preview: &str) -> Option<String> {
    preview
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(|line| normalize_inline_separators(&redact_sensitive_text(line)))
}

fn task_live_tail(state: &MissionControlState, task_id: &ActivityId) -> Vec<String> {
    let mut events = state
        .nodes
        .values()
        .filter(|node| node.id == *task_id || activity_is_descendant_of(state, &node.id, task_id))
        .collect::<Vec<_>>();
    events.sort_by(|left, right| {
        right
            .own_update_sequence
            .cmp(&left.own_update_sequence)
            .then_with(|| right.id.as_str().cmp(left.id.as_str()))
    });

    let mut lines = Vec::new();
    for node in events {
        for line in subagent_card_activity_lines(node) {
            lines.push(line);
            if lines.len() == state.subagent_card_rows() {
                lines.reverse();
                return lines;
            }
        }
    }
    lines.reverse();
    lines
}

fn activity_is_descendant_of(
    state: &MissionControlState,
    id: &ActivityId,
    ancestor: &ActivityId,
) -> bool {
    let mut parent = state.nodes.get(id).and_then(|node| node.parent_id.as_ref());
    let mut remaining = state.nodes.len();
    while let Some(parent_id) = parent {
        if parent_id == ancestor {
            return true;
        }
        if remaining == 0 {
            break;
        }
        remaining -= 1;
        parent = state
            .nodes
            .get(parent_id)
            .and_then(|node| node.parent_id.as_ref());
    }
    false
}

fn subagent_card_activity_lines(node: &crate::tui::activity::ActivityNode) -> Vec<String> {
    match node.kind {
        crate::output::ActivityKind::SubagentTask if node.preview.trim().is_empty() => Vec::new(),
        crate::output::ActivityKind::Tool => subagent_card_tool_activity_lines(node),
        crate::output::ActivityKind::Assistant if node.metadata.label.starts_with("reasoning") => {
            subagent_card_reasoning_activity_lines(node)
        }
        crate::output::ActivityKind::Assistant => {
            let source = if node.preview.trim().is_empty() {
                &node.metadata.label
            } else {
                &node.preview
            };
            subagent_card_activity_source_lines(source, "agent")
        }
        crate::output::ActivityKind::SubagentTask => {
            subagent_card_activity_source_lines(&node.preview, "agent")
        }
        crate::output::ActivityKind::Diagnostic => subagent_card_activity_source_lines(
            if node.preview.trim().is_empty() {
                &node.metadata.label
            } else {
                &node.preview
            },
            "diagnostic",
        ),
        crate::output::ActivityKind::Hook => {
            subagent_card_activity_source_lines(&node.metadata.label, "hook")
        }
        crate::output::ActivityKind::ProviderContextInjection => {
            subagent_card_activity_source_lines(&node.metadata.label, "provider context injection")
        }
        crate::output::ActivityKind::SubagentBatch => {
            subagent_card_activity_source_lines(&node.metadata.label, "subagent batch")
        }
        crate::output::ActivityKind::Compaction => {
            subagent_card_activity_source_lines(&node.metadata.label, "compaction")
        }
    }
}

fn subagent_card_reasoning_activity_lines(
    node: &crate::tui::activity::ActivityNode,
) -> Vec<String> {
    let label = subagent_card_sanitized_line(&node.metadata.label)
        .unwrap_or_else(|| "reasoning".to_string());
    let latest = node
        .metadata
        .detail
        .as_deref()
        .and_then(|detail| detail.lines().rev().find(|line| !line.trim().is_empty()))
        .and_then(subagent_card_sanitized_line)
        .map(|line| strip_reasoning_number(&line));
    let count = label
        .strip_prefix("reasoning summaries ×")
        .and_then(|count| count.parse::<usize>().ok());

    match (count, latest) {
        (Some(0 | 1), Some(latest)) => vec![format!("reasoning • {latest}")],
        (Some(count), Some(latest)) => {
            vec![format!("reasoning summaries ×{count} • {latest}")]
        }
        (_, Some(latest)) if !label.contains('•') => vec![format!("reasoning • {latest}")],
        _ => vec![label],
    }
}

fn strip_reasoning_number(line: &str) -> String {
    let digits = line.bytes().take_while(u8::is_ascii_digit).count();
    line.get(digits..)
        .and_then(|rest| rest.strip_prefix('.'))
        .map(str::trim_start)
        .unwrap_or(line)
        .to_string()
}

fn subagent_card_tool_activity_lines(node: &crate::tui::activity::ActivityNode) -> Vec<String> {
    if node.tool_detail.is_none() && !node.preview.trim().is_empty() {
        return subagent_card_activity_source_lines(&node.preview, "tool");
    }
    let status = match node.status {
        ActivityStatus::Queued => "○",
        ActivityStatus::Running | ActivityStatus::Writing => "●",
        ActivityStatus::Success => "✓",
        ActivityStatus::Failed => "✗",
        ActivityStatus::Canceled => "⊘",
    };
    let (name, label) = node.tool_detail.as_ref().map_or_else(
        || ("tool".to_string(), node.metadata.label.clone()),
        |detail| (detail.tool_name.to_string(), detail.label.to_string()),
    );
    let Some(name) = subagent_card_sanitized_line(&name) else {
        return Vec::new();
    };
    let label = subagent_card_sanitized_line(&label)
        .filter(|label| !label.eq_ignore_ascii_case(&name))
        .map(|label| strip_tool_prefix(&label, &name).to_string());
    let summary = label.map_or_else(|| name.clone(), |label| format!("{name} • {label}"));
    vec![format!("{summary} • {status}")]
}

fn subagent_card_activity_source_lines(source: &str, prefix: &str) -> Vec<String> {
    source
        .lines()
        .rev()
        .filter_map(subagent_card_sanitized_line)
        .map(|line| {
            if line.eq_ignore_ascii_case(prefix) {
                prefix.to_string()
            } else {
                let line = strip_tool_prefix(&line, prefix);
                format!("{prefix} • {line}")
            }
        })
        .collect()
}

fn strip_tool_prefix<'a>(label: &'a str, tool: &str) -> &'a str {
    let Some(rest) = label.get(tool.len()..) else {
        return label;
    };
    if label[..tool.len()].eq_ignore_ascii_case(tool)
        && rest
            .chars()
            .next()
            .is_some_and(|ch| ch.is_whitespace() || ch == '•' || ch == '·')
    {
        rest.trim_start_matches([' ', '\t', '•', '·'])
    } else {
        label
    }
}

fn subagent_card_summary_from_children(
    state: &MissionControlState,
    batch_id: Option<&ActivityId>,
    children: &[TranscriptCardChild],
    node: Option<&crate::tui::activity::ActivityNode>,
) -> SubagentCardSummary {
    let (done, failed, running) = children.iter().fold(
        (0usize, 0usize, 0usize),
        |(done, failed, running), child| match child.status {
            TranscriptCardStatus::Success => (done + 1, failed, running),
            TranscriptCardStatus::Failed => (done, failed + 1, running),
            TranscriptCardStatus::Running => (done, failed, running + 1),
            TranscriptCardStatus::Canceled => (done + 1, failed, running),
            TranscriptCardStatus::None => (done, failed, running),
        },
    );
    let total = children
        .len()
        .max(node.and_then(subagent_card_total_from_fields).unwrap_or(0));
    let selection = batch_id.and_then(|id| state.subagent_card_selection.get(id));
    let selected = batch_id.and_then(|batch_id| {
        let pinned = selection
            .filter(|selection| !selection.follow_live)
            .and_then(|selection| selection.task_id.as_ref())
            .and_then(|task_id| {
                children
                    .iter()
                    .find(|child| child.activity_id.as_ref() == Some(task_id))
            });
        let candidate = if selection.is_some_and(|selection| selection.follow_live) {
            children
                .iter()
                .filter(|child| child.status == TranscriptCardStatus::Running)
                .max_by_key(|child| child.update_sequence)
                .or_else(|| children.iter().max_by_key(|child| child.update_sequence))
        } else {
            children.first()
        };
        pinned.or(candidate).and_then(|child| {
            child.activity_id.clone().or_else(|| {
                (!child.task_id.is_empty())
                    .then(|| ActivityId::new(format!("{}/{}", batch_id.as_str(), child.task_id)))
            })
        })
    });

    SubagentCardSummary {
        total: total.max(done + failed + running),
        done,
        failed,
        running,
        selected_task_id: selected
            .as_ref()
            .map(|id| id.as_str().rsplit('/').next().unwrap_or("").to_string()),
        follow_live: selection.is_some_and(|selection| selection.follow_live),
        batch_id: batch_id.cloned(),
    }
}

fn subagent_card_total_from_fields(node: &crate::tui::activity::ActivityNode) -> Option<usize> {
    node.metadata.fields.iter().find_map(|(key, value)| {
        (key == "tasks")
            .then(|| value.trim().parse::<usize>().ok())
            .flatten()
    })
}

fn legacy_diagnostic_card(id: TranscriptCardId, entry: &str) -> TranscriptCard {
    basic_card(
        id,
        TranscriptCardRole::Diagnostic,
        "Legacy diagnostic",
        entry,
    )
}

fn subagent_card_status_from_activity(status: ActivityStatus) -> TranscriptCardStatus {
    match status {
        ActivityStatus::Queued => TranscriptCardStatus::None,
        status => transcript_status_from_activity(status),
    }
}

fn subagent_card_status_from_text(text: &str) -> TranscriptCardStatus {
    if text.trim() == "queued" {
        TranscriptCardStatus::None
    } else {
        status_from_text(text)
    }
}

pub(super) fn transcript_status_from_activity(status: ActivityStatus) -> TranscriptCardStatus {
    match status {
        ActivityStatus::Queued | ActivityStatus::Running | ActivityStatus::Writing => {
            TranscriptCardStatus::Running
        }
        ActivityStatus::Success => TranscriptCardStatus::Success,
        ActivityStatus::Failed => TranscriptCardStatus::Failed,
        ActivityStatus::Canceled => TranscriptCardStatus::Canceled,
    }
}

fn status_from_tool_body(body: &str) -> TranscriptCardStatus {
    match body.trim_start().chars().next() {
        Some('✓') => TranscriptCardStatus::Success,
        Some('✗') => TranscriptCardStatus::Failed,
        Some('●' | '⟳' | '○') => TranscriptCardStatus::Running,
        Some('⊘') => TranscriptCardStatus::Canceled,
        _ => TranscriptCardStatus::None,
    }
}

fn status_from_text(text: &str) -> TranscriptCardStatus {
    match text.trim() {
        "queued" | "running" | "writing" => TranscriptCardStatus::Running,
        "completed" | "success" => TranscriptCardStatus::Success,
        "failed" | "failure" => TranscriptCardStatus::Failed,
        "canceled" | "cancelled" => TranscriptCardStatus::Canceled,
        _ => TranscriptCardStatus::None,
    }
}

pub(super) fn bounded_lines(text: &str, max_lines: usize) -> String {
    let text = redact_sensitive_text(text.trim_end_matches('\n'));
    if text.is_empty() {
        return String::new();
    }
    text.lines()
        .take(max_lines)
        .map(|line| truncate_preview_line(line, PREVIEW_LINE_MAX_DISPLAY_WIDTH))
        .collect::<Vec<_>>()
        .join("\n")
}

fn truncate_preview_line(line: &str, max_width: usize) -> String {
    const MARKER: &str = "… [truncated]";
    if UnicodeWidthStr::width(line) <= max_width {
        return line.to_string();
    }
    let marker_width = UnicodeWidthStr::width(MARKER);
    let content_width = max_width.saturating_sub(marker_width);
    let mut out = String::new();
    let mut width = 0usize;
    for grapheme in line.graphemes(true) {
        let next_width = width.saturating_add(UnicodeWidthStr::width(grapheme));
        if next_width > content_width {
            break;
        }
        out.push_str(grapheme);
        width = next_width;
    }
    out.push_str(MARKER);
    out
}

fn subagent_card_sanitized_line(source: &str) -> Option<String> {
    let sanitized = normalize_inline_separators(&transcript::sanitize_preview(
        &redact_sensitive_text(source.trim()),
    ));
    (!sanitized.is_empty())
        .then(|| truncate_preview_line(&sanitized, PREVIEW_LINE_MAX_DISPLAY_WIDTH))
}
