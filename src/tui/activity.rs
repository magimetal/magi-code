use super::transcript::sanitize_preview;
use crate::output::{
    is_credential_like_key, redact_sensitive_text, ActivityId, ActivityKind, ActivityMetadata,
    ActivityStatus,
};

const MAX_PREVIEW_CHARS: usize = 4000;

#[derive(Debug, Clone)]
pub(crate) struct ActivityNode {
    pub(crate) id: ActivityId,
    pub(crate) parent_id: Option<ActivityId>,
    pub(crate) kind: ActivityKind,
    pub(crate) status: ActivityStatus,
    pub(crate) metadata: ActivityMetadata,
    pub(crate) preview: String,
    pub(crate) preview_truncated: bool,
}

pub(crate) fn activity_detail_text(node: &ActivityNode) -> String {
    let mut text = format!(
        "{} {}\n{} {}\n{} {}\n{} {}",
        activity_status_mark(node.status),
        activity_status_label(node.status),
        "id:",
        node.id.as_str(),
        "type:",
        activity_kind_label(&node.kind),
        "label:",
        redact_sensitive_text(&node.metadata.label)
    );

    if let Some(detail) = &node.metadata.detail {
        text.push_str("\nsummary: ");
        text.push_str(&redact_sensitive_text(detail));
    }

    if !node.metadata.fields.is_empty() {
        text.push_str("\n\nMetadata");
        for (key, value) in &node.metadata.fields {
            text.push_str("\n  ");
            text.push_str(&display_metadata_key(key));
            text.push_str(": ");
            text.push_str(&redact_activity_metadata_value(key, value));
        }
    }

    if node.preview_truncated {
        text.push_str("\n\nPreview truncated: showing latest sanitized output only.");
    }
    if !node.preview.is_empty() {
        text.push_str("\n\nSanitized output preview\n");
        text.push_str(&node.preview);
    }
    text
}

pub(crate) fn activity_status_mark(status: ActivityStatus) -> &'static str {
    match status {
        ActivityStatus::Queued => "○",
        ActivityStatus::Running => "●",
        ActivityStatus::Success => "✓",
        ActivityStatus::Failed => "✗",
        ActivityStatus::Canceled => "⊘",
    }
}

fn activity_status_label(status: ActivityStatus) -> &'static str {
    match status {
        ActivityStatus::Queued => "QUEUED",
        ActivityStatus::Running => "RUNNING",
        ActivityStatus::Success => "SUCCESS",
        ActivityStatus::Failed => "FAILED",
        ActivityStatus::Canceled => "CANCELED",
    }
}

fn activity_kind_label(kind: &ActivityKind) -> &'static str {
    match kind {
        ActivityKind::Tool => "tool",
        ActivityKind::SubagentBatch => "subagent batch",
        ActivityKind::SubagentTask => "subagent task",
        ActivityKind::Assistant => "assistant",
        ActivityKind::Diagnostic => "diagnostic",
    }
}

pub(crate) fn compact_activity_metadata(fields: &[(String, String)], max_fields: usize) -> String {
    fields
        .iter()
        .take(max_fields)
        .map(|(key, value)| compact_activity_metadata_part(key, value))
        .collect::<Vec<_>>()
        .join(" · ")
}

fn compact_activity_metadata_part(key: &str, value: &str) -> String {
    let value = redact_activity_metadata_value(key, value);
    match key {
        "identity" => format!("identity: {value}"),
        _ => format!("{} {value}", display_metadata_key(key)),
    }
}

fn display_metadata_key(key: &str) -> String {
    match key {
        "exit_code" => "exit".to_string(),
        "output_lines" => "lines".to_string(),
        "edit_count" => "edits".to_string(),
        "matches_returned" => "matches".to_string(),
        other => other.replace('_', " "),
    }
}

fn redact_activity_metadata_value(key: &str, value: &str) -> String {
    if is_credential_like_key(key) {
        "<redacted>".to_string()
    } else {
        redact_sensitive_text(value)
    }
}

pub(super) fn append_preview(node: &mut ActivityNode, preview: &str) {
    node.preview.push_str(&sanitize_preview(preview));
    if node.kind == ActivityKind::Assistant {
        return;
    }
    if truncate_front(&mut node.preview, MAX_PREVIEW_CHARS) {
        node.preview_truncated = true;
    }
}

pub(super) fn final_preview_detail(tool_name: &str) -> String {
    match tool_name {
        "bash" | "shell" => "bash preview: final output only".to_string(),
        _ => "final tool output preview".to_string(),
    }
}

fn truncate_front(text: &mut String, max: usize) -> bool {
    if text.len() <= max {
        return false;
    }
    let keep_from = text
        .char_indices()
        .map(|(i, _)| i)
        .find(|i| *i >= text.len() - max)
        .unwrap_or(text.len());
    text.replace_range(0..keep_from, "…");
    true
}

#[cfg(test)]
pub(crate) const MAX_PREVIEW_CHARS_FOR_TESTS: usize = MAX_PREVIEW_CHARS;
