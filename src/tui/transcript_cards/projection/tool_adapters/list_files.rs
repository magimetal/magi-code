use super::*;
pub(super) fn list_files_card(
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
        .unwrap_or_else(|| transcript_tool_status(state, id.entry_index));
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
        body_lines: Vec::new(),
        children: Vec::new(),
        activity_rows: Vec::new(),
        subagent_card: None,
    }
}

fn list_files_count(metadata: Option<&serde_json::Value>, key: &str) -> Option<usize> {
    metadata
        .and_then(|value| value.get(key))
        .and_then(serde_json::Value::as_u64)
        .and_then(|value| usize::try_from(value).ok())
}
