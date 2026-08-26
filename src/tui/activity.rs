use super::transcript::sanitize_preview;
use crate::{
    output::{
        ActivityEvent, ActivityId, ActivityKind, ActivityMetadata, ActivityStatus,
        is_credential_like_key, redact_sensitive_text,
    },
    rendering::{DisplayLine, DisplayRole, DisplaySpan, render},
    tui::{PADDED_INLINE_SEPARATOR, normalize_inline_separators},
};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

pub(crate) const MAX_ACTIVITY_PREVIEW_BYTES: usize = 16 * 1024;
pub(crate) const MAX_ACTIVITY_PREVIEW_LINES: usize = 200;

#[derive(Debug, Default, Clone)]
pub(crate) struct ReasoningSummaryGroup {
    items: Vec<(ActivityId, Vec<String>)>,
}

impl ReasoningSummaryGroup {
    pub(crate) fn reset(&mut self) {
        self.items.clear();
    }
    pub(crate) fn append_identity_event(
        &mut self,
        id: ActivityId,
        parent_id: Option<ActivityId>,
        text: &str,
    ) -> Option<ActivityEvent> {
        let lines = text
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(str::to_string)
            .collect::<Vec<_>>();
        if lines.is_empty() {
            return None;
        }
        let entry = self.items.iter_mut().find(|(entry_id, _)| *entry_id == id);
        let lines = if let Some((_, existing)) = entry {
            *existing = lines;
            existing.clone()
        } else {
            self.items.push((id.clone(), lines));
            self.items
                .last()
                .map(|(_, lines)| lines.clone())
                .unwrap_or_default()
        };
        let metadata = ActivityMetadata::reasoning(&lines);
        Some(ActivityEvent::Started {
            id,
            parent_id,
            kind: ActivityKind::Assistant,
            status: ActivityStatus::Success,
            metadata,
        })
    }
}

#[derive(Debug, Clone)]
pub(crate) struct ActivityNode {
    pub(crate) id: ActivityId,
    pub(crate) parent_id: Option<ActivityId>,
    pub(crate) kind: ActivityKind,
    pub(crate) status: ActivityStatus,
    pub(crate) started_at: chrono::DateTime<chrono::Local>,
    pub(crate) update_sequence: u64,
    pub(crate) own_update_sequence: u64,
    pub(crate) preview: String,
    pub(crate) preview_truncated: bool,
    pub(crate) tool_detail: Option<crate::output::ToolActivityDetail>,
    pub(crate) metadata: ActivityMetadata,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ActivityDetailLines {
    pub(crate) summary: Vec<DisplayLine>,
    pub(crate) body: Vec<DisplayLine>,
    pub(crate) metadata_header: Option<usize>,
}

pub(crate) fn disclosure_marker(expanded: bool) -> &'static str {
    if expanded { "▾" } else { "▸" }
}

pub(crate) fn activity_detail_lines(
    node: &ActivityNode,
    metadata_expanded: bool,
) -> ActivityDetailLines {
    if node.kind == ActivityKind::SubagentTask {
        return subagent_task_detail_lines(node);
    }

    if let Some(detail) = &node.tool_detail {
        return tool_activity_detail_lines(detail, metadata_expanded);
    }
    let mut summary = vec![
        field_line(
            "status",
            format!(
                "{} {}",
                activity_status_mark(node.status),
                activity_status_label(node.status)
            ),
        ),
        field_line("id", node.id.as_str()),
        field_line("type", activity_kind_label(&node.kind)),
        field_line(
            "label",
            normalize_inline_separators(&redact_sensitive_text(&node.metadata.label)),
        ),
    ];
    let mut body = Vec::new();
    if let Some(detail) = &node.metadata.detail {
        let redacted_detail = redact_sensitive_text(detail);
        let detail_lines = redacted_detail.lines().collect::<Vec<_>>();
        if detail_lines.len() > 1 && node.metadata.label.starts_with("reasoning summaries ×") {
            summary.push(field_line(
                "summary",
                format!("{} lines", detail_lines.len()),
            ));
            body.push(section_line("Detail"));
            body.extend(detail_lines.into_iter().map(DisplayLine::plain));
        } else {
            summary.push(field_line(
                "summary",
                normalize_inline_separators(&redacted_detail),
            ));
        }
    }
    let metadata_header = if node.metadata.fields.is_empty() {
        None
    } else {
        let header = body.len();
        body.push(section_line(format!(
            "{} Metadata",
            disclosure_marker(metadata_expanded)
        )));
        if metadata_expanded {
            for (key, value) in &node.metadata.fields {
                body.push(field_line(
                    display_metadata_key(key),
                    redact_activity_metadata_value(key, value),
                ));
            }
        }
        Some(header)
    };
    if !node.preview.is_empty() {
        if !body.is_empty() {
            body.push(DisplayLine::plain(""));
        }
        body.push(section_line("Sanitized output preview"));
        body.extend(render_activity_preview_lines(&node.preview));
    }
    ActivityDetailLines {
        summary,
        body,
        metadata_header,
    }
}

fn subagent_task_detail_lines(node: &ActivityNode) -> ActivityDetailLines {
    let mut summary = vec![
        field_line(
            "status",
            format!(
                "{} {}",
                activity_status_mark(node.status),
                activity_status_label(node.status)
            ),
        ),
        field_line("id", node.id.as_str()),
        field_line("type", "subagent task"),
        field_line(
            "label",
            normalize_inline_separators(&redact_sensitive_text(&node.metadata.label)),
        ),
    ];
    for (key, value) in &node.metadata.fields {
        if matches!(key.as_str(), "identity" | "agent") {
            summary.push(field_line(
                display_metadata_key(key),
                redact_activity_metadata_value(key, value),
            ));
        }
    }
    let mut body = Vec::new();
    if !node.preview.is_empty() {
        body.push(section_line("Sanitized output preview"));
        body.extend(render_activity_preview_lines(&redact_sensitive_text(
            &node.preview,
        )));
    }
    ActivityDetailLines {
        summary,
        body,
        metadata_header: None,
    }
}

fn tool_activity_detail_lines(
    detail: &crate::output::ToolActivityDetail,
    metadata_expanded: bool,
) -> ActivityDetailLines {
    let summary = vec![
        DisplayLine::plain(format!("Status: {}", activity_status_label(detail.status))),
        DisplayLine::plain(format!(
            "Tool • {} • {}",
            redact_sensitive_text(&detail.tool_name),
            detail.label
        )),
    ];
    let params = serde_json::json!({ "params": detail.params, "metadata": detail.metadata });
    let json = serde_json::to_string_pretty(&params).unwrap_or_else(|_| "{}".to_string());
    let separator = DisplayLine::plain("─");
    let mut body = vec![separator.clone()];
    let metadata_header = body.len();
    body.push(section_line(format!(
        "{} Metadata / Params",
        disclosure_marker(metadata_expanded)
    )));
    if metadata_expanded {
        body.extend(crate::rendering::render(
            &json,
            crate::rendering::RenderInputKind::Code {
                language: Some("json".to_string()),
            },
        ));
    }
    body.push(separator);
    body.push(section_line("Sanitized Output:"));
    body.extend(crate::rendering::render(
        &detail.output,
        crate::rendering::RenderInputKind::Plain,
    ));
    if let Some(diff) = &detail.applied_diff {
        body.push(section_line("Applied Diff:"));
        body.extend(crate::rendering::render(
            diff,
            crate::rendering::RenderInputKind::Diff,
        ));
    }
    ActivityDetailLines {
        summary,
        body,
        metadata_header: Some(metadata_header),
    }
}

fn section_line<T: Into<String>>(text: T) -> DisplayLine {
    DisplayLine::from_span(text, DisplayRole::Heading)
}

fn field_line(label: impl AsRef<str>, value: impl AsRef<str>) -> DisplayLine {
    DisplayLine {
        spans: vec![
            DisplaySpan::new(label.as_ref(), DisplayRole::ListMarker),
            DisplaySpan::new(": ", DisplayRole::Punctuation),
            DisplaySpan::new(value.as_ref(), DisplayRole::Plain),
        ],
    }
}

fn render_activity_preview_lines(preview: &str) -> Vec<DisplayLine> {
    let mut out = Vec::new();
    let mut plain = Vec::new();
    let mut diff = Vec::new();
    let mut in_diff = false;

    for line in preview.split('\n') {
        if line == "DIFF:" || line == "Diff preview" {
            flush_plain(&mut out, &mut plain);
            in_diff = true;
            out.push(section_line("Diff preview"));
            continue;
        }
        if in_diff {
            diff.push(line.to_string());
        } else {
            plain.push(line.to_string());
        }
    }
    flush_plain(&mut out, &mut plain);
    if !diff.is_empty() {
        while diff.last().is_some_and(|line| line.is_empty()) {
            diff.pop();
        }
        out.extend(render(
            &diff.join("\n"),
            crate::rendering::RenderInputKind::Diff,
        ));
    }
    out
}

fn flush_plain(out: &mut Vec<DisplayLine>, lines: &mut Vec<String>) {
    if lines.is_empty() {
        return;
    }
    while lines.last().is_some_and(|line| line.is_empty()) {
        lines.pop();
    }
    out.extend(lines.drain(..).map(DisplayLine::plain));
}

pub(crate) fn activity_status_mark(status: ActivityStatus) -> &'static str {
    match status {
        ActivityStatus::Queued => "○",
        ActivityStatus::Running | ActivityStatus::Writing => "●",
        ActivityStatus::Success => "✓",
        ActivityStatus::Failed => "✗",
        ActivityStatus::Canceled => "⊘",
    }
}

fn activity_status_label(status: ActivityStatus) -> &'static str {
    match status {
        ActivityStatus::Queued => "QUEUED",
        ActivityStatus::Running => "RUNNING",
        ActivityStatus::Writing => "WRITING",
        ActivityStatus::Success => "SUCCESS",
        ActivityStatus::Failed => "FAILED",
        ActivityStatus::Canceled => "CANCELED",
    }
}

fn activity_kind_label(kind: &ActivityKind) -> &'static str {
    match kind {
        ActivityKind::Tool => "tool",
        ActivityKind::Hook => "hook",
        ActivityKind::ProviderContextInjection => "provider context injection",
        ActivityKind::SubagentBatch => "subagent batch",
        ActivityKind::SubagentTask => "subagent task",
        ActivityKind::Assistant => "assistant",
        ActivityKind::Diagnostic => "diagnostic",
        ActivityKind::Compaction => "compaction",
    }
}

pub(crate) fn compact_activity_metadata(fields: &[(String, String)], max_fields: usize) -> String {
    fields
        .iter()
        .take(max_fields)
        .map(|(key, value)| compact_activity_metadata_part(key, value))
        .collect::<Vec<_>>()
        .join(PADDED_INLINE_SEPARATOR)
}

fn compact_activity_metadata_part(key: &str, value: &str) -> String {
    let value = normalize_inline_separators(&redact_activity_metadata_value(key, value));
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

pub(crate) fn truncate_display_width(value: &str, max_width: usize) -> String {
    if max_width == 0 {
        return String::new();
    }
    if UnicodeWidthStr::width(value) <= max_width {
        return value.to_string();
    }

    let marker_width = UnicodeWidthStr::width("…");
    if max_width <= marker_width {
        return "…".to_string();
    }

    let content_width = max_width - marker_width;
    let mut truncated = String::new();
    let mut width = 0usize;
    for grapheme in value.graphemes(true) {
        let next_width = width.saturating_add(UnicodeWidthStr::width(grapheme));
        if next_width > content_width {
            break;
        }
        truncated.push_str(grapheme);
        width = next_width;
    }
    truncated.push('…');
    truncated
}

pub(super) fn append_preview(node: &mut ActivityNode, preview: &str) {
    if node.preview_truncated {
        return;
    }
    let mut combined = String::with_capacity(node.preview.len().saturating_add(preview.len()));
    combined.push_str(&node.preview);
    combined.push_str(&sanitize_preview(preview));
    let (bounded, truncated) = bound_preview(&combined);
    node.preview = bounded;
    node.preview_truncated |= truncated;
}

pub(crate) fn sanitize_and_bound_preview(preview: &str) -> String {
    let sanitized = sanitize_preview(preview);
    bound_preview(&sanitized).0
}

fn bound_preview(text: &str) -> (String, bool) {
    let mut truncated = false;
    let mut by_lines = String::new();
    for (index, line) in text.split_inclusive('\n').enumerate() {
        if index >= MAX_ACTIVITY_PREVIEW_LINES {
            truncated = true;
            break;
        }
        by_lines.push_str(line);
    }
    if !truncated && text.lines().count() > MAX_ACTIVITY_PREVIEW_LINES {
        truncated = true;
    }

    if by_lines.len() > MAX_ACTIVITY_PREVIEW_BYTES {
        truncated = true;
    }
    let mut out = String::new();
    for ch in by_lines.chars() {
        if out.len().saturating_add(ch.len_utf8()) > MAX_ACTIVITY_PREVIEW_BYTES {
            truncated = true;
            break;
        }
        out.push(ch);
    }
    (out, truncated)
}

#[cfg(test)]
mod tests {
    use super::*;

    const OLD_ACTIVITY_PREVIEW_TRUNCATED_MARKER: &str = "[… activity preview truncated …]";

    #[test]
    fn bound_preview_limits_bytes_without_visible_marker() {
        let (bounded, truncated) = bound_preview(&"x".repeat(MAX_ACTIVITY_PREVIEW_BYTES + 1));

        assert!(truncated);
        assert!(bounded.len() <= MAX_ACTIVITY_PREVIEW_BYTES);
        assert!(!bounded.contains(OLD_ACTIVITY_PREVIEW_TRUNCATED_MARKER));
    }

    #[test]
    fn bound_preview_limits_lines_without_visible_marker() {
        let (bounded, truncated) = bound_preview(&"line\n".repeat(MAX_ACTIVITY_PREVIEW_LINES + 20));

        assert!(truncated);
        assert!(bounded.lines().count() <= MAX_ACTIVITY_PREVIEW_LINES);
        assert!(!bounded.contains(OLD_ACTIVITY_PREVIEW_TRUNCATED_MARKER));
    }

    #[test]
    fn disclosure_marker_matches_tree_and_detail_states() {
        assert_eq!(disclosure_marker(false), "▸");
        assert_eq!(disclosure_marker(true), "▾");
    }

    #[test]
    fn tool_detail_collapses_only_metadata_section() {
        let detail = crate::output::ToolActivityDetail {
            tool_name: "read".into(),
            label: "read file".into(),
            params: serde_json::json!({"path":"secret-path"}),
            metadata: serde_json::json!({"lines":3}),
            status: ActivityStatus::Success,
            output: "visible output".into(),
            applied_diff: None,
        };

        let lines = tool_activity_detail_lines(&detail, false);
        let body = lines
            .body
            .iter()
            .map(DisplayLine::plain_text)
            .collect::<Vec<_>>();
        assert!(body.iter().any(|line| line == "▸ Metadata / Params"));
        assert!(!body.iter().any(|line| line.contains("secret-path")));
        assert!(body.iter().any(|line| line == "Sanitized Output:"));
        assert!(body.iter().any(|line| line == "visible output"));
        assert_eq!(lines.metadata_header, Some(1));
    }

    #[test]
    fn tool_detail_uses_exact_section_order_and_diff_roles() {
        let detail = crate::output::ToolActivityDetail {
            tool_name: "hash_edit".into(),
            label: "hash_edit src/lib.rs".into(),
            params: serde_json::json!({"input":"patch"}),
            metadata: serde_json::json!({"files_changed":1}),
            status: ActivityStatus::Success,
            output: "applied patch".into(),
            applied_diff: Some(
                "diff --git a/src/lib.rs b/src/lib.rs\n@@ -1 +1 @@\n-old\n+new".into(),
            ),
        };

        let lines = tool_activity_detail_lines(&detail, true);
        assert_eq!(lines.summary[0].plain_text(), "Status: SUCCESS");
        assert_eq!(
            lines.summary[1].plain_text(),
            "Tool • hash_edit • hash_edit src/lib.rs"
        );
        let body = lines
            .body
            .iter()
            .map(DisplayLine::plain_text)
            .collect::<Vec<_>>();
        let metadata = body
            .iter()
            .position(|line| line == "▾ Metadata / Params")
            .unwrap();
        let output = body
            .iter()
            .position(|line| line == "Sanitized Output:")
            .unwrap();
        let diff = body
            .iter()
            .position(|line| line == "Applied Diff:")
            .unwrap();
        assert!(metadata < output && output < diff, "{body:?}");
        assert!(body.iter().any(|line| line == "applied patch"));
        assert!(lines.body.iter().any(|line| {
            line.plain_text() == "-old"
                && line
                    .spans
                    .first()
                    .is_some_and(|span| span.role == DisplayRole::DiffRemoved)
        }));
        assert!(lines.body.iter().any(|line| {
            line.plain_text() == "+new"
                && line
                    .spans
                    .first()
                    .is_some_and(|span| span.role == DisplayRole::DiffInserted)
        }));
    }
}
