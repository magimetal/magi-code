//! Read-only access to this session's PSM summaries and the saved records behind them.
use super::{ToolResult, ToolResultDisplay, contract::tool_name};
use crate::{
    output::{ToolDispatchContext, redact_sensitive_text},
    sessions::progressive_summaries::history::{self, Lookup, SummaryEntry},
};
use serde::Deserialize;
use serde_json::{Value, json};

pub(super) const LIST_DEFAULT_LIMIT: usize = 30;
pub(super) const LIST_MAX_LIMIT: usize = 100;
pub(super) const GET_PAGE_BYTES: usize = 16 * 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct SessionHistoryArgs {
    action: Action,
    before_event_id: Option<String>,
    #[serde(rename = "type")]
    event_type: Option<EntryType>,
    query: Option<String>,
    limit: Option<usize>,
    event_id: Option<String>,
    include_result: Option<bool>,
    offset: Option<usize>,
}

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "snake_case")]
enum Action {
    List,
    Get,
}

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "snake_case")]
enum EntryType {
    UserInput,
    AssistantOutput,
    ToolCall,
}

impl EntryType {
    fn as_str(self) -> &'static str {
        match self {
            Self::UserInput => "user_input",
            Self::AssistantOutput => "assistant_output",
            Self::ToolCall => "tool_call",
        }
    }
}

pub(super) fn run(
    arguments: SessionHistoryArgs,
    context: &ToolDispatchContext,
) -> anyhow::Result<ToolResult> {
    let hook = &context.hook_context;
    let (Some(session_path), Some(session_id)) = (&hook.session_path, &hook.session_id) else {
        anyhow::bail!("session_history requires a saved session; this run has no session");
    };
    let (action, value) = match arguments.action {
        Action::List => ("list", list(&arguments, session_path, session_id)?),
        Action::Get => ("get", get(&arguments, session_path, session_id, context)?),
    };
    Ok(ToolResult {
        tool_name: tool_name::SESSION_HISTORY.to_string(),
        success: true,
        content: value.to_string(),
        metadata: json!({"action": action}),
        display: ToolResultDisplay::default(),
    })
}

fn list(
    arguments: &SessionHistoryArgs,
    session_path: &std::path::Path,
    session_id: &str,
) -> anyhow::Result<Value> {
    let limit = arguments.limit.unwrap_or(LIST_DEFAULT_LIMIT);
    anyhow::ensure!(
        (1..=LIST_MAX_LIMIT).contains(&limit),
        "session_history limit must be from 1 to {LIST_MAX_LIMIT}"
    );
    let query = arguments.query.as_deref().map(str::to_lowercase);
    let entries = history::list_entries(session_path, session_id)?;
    let mut newest_first = entries.iter().rev();
    if let Some(cursor) = &arguments.before_event_id {
        // Sidecar order, not ID order, defines "before".
        anyhow::ensure!(
            newest_first.any(|entry| &entry.event_id == cursor),
            "session_history before_event_id is not a listed entry"
        );
    }
    let mut matching = newest_first.filter(|entry| {
        !is_session_history_call(entry)
            && arguments
                .event_type
                .is_none_or(|kind| entry.event_type == kind.as_str())
            && query
                .as_deref()
                .is_none_or(|query| entry.summary.to_lowercase().contains(query))
    });
    let page: Vec<&SummaryEntry> = matching.by_ref().take(limit).collect();
    let has_more = matching.next().is_some();
    Ok(json!({
        "entries": page.iter().map(|entry| json!({
            "event_id": entry.event_id,
            "type": entry.event_type,
            "summary": entry.summary,
            "has_result": entry.response_id.is_some(),
        })).collect::<Vec<_>>(),
        "next_cursor": page.last().filter(|_| has_more).map(|entry| &entry.event_id),
        "has_more": has_more,
    }))
}

fn is_session_history_call(entry: &SummaryEntry) -> bool {
    entry.event_type == "tool_call"
        && entry
            .summary
            .strip_prefix(tool_name::SESSION_HISTORY)
            .is_some_and(|rest| rest.starts_with(':'))
}

fn get(
    arguments: &SessionHistoryArgs,
    session_path: &std::path::Path,
    session_id: &str,
    context: &ToolDispatchContext,
) -> anyhow::Result<Value> {
    let event_id = arguments
        .event_id
        .as_deref()
        .filter(|id| !id.trim().is_empty())
        .ok_or_else(|| anyhow::anyhow!("session_history get requires event_id"))?;
    let include_result = arguments.include_result.unwrap_or(false);
    let record = match history::find_record(
        session_path,
        session_id,
        event_id,
        include_result,
        &context.cancellation,
    )? {
        Lookup::Found(record) => record,
        Lookup::NotFound => anyhow::bail!(
            "session_history event_id not found: list entries first and pass a listed event_id"
        ),
        Lookup::ScanLimitExceeded => {
            anyhow::bail!("session_history stopped: session history exceeds scan limits")
        }
    };
    let payload = &record.payload;
    let mut result_status = Value::Null;
    let (document, origin) = match record.event_type.as_str() {
        "tool_call" => {
            let mut call = json!({"name": payload["name"], "arguments": payload["arguments"]});
            if include_result {
                result_status = json!(match &record.result {
                    None => "no_result",
                    Some(result) if result.withheld => "withheld",
                    Some(_) => "included",
                });
                if let Some(result) = &record.result {
                    call["result"] = json!({"success": result.success, "content": result.content});
                }
            }
            (call.to_string(), Value::Null)
        }
        _ => (
            payload["text"].as_str().unwrap_or_default().to_owned(),
            payload["origin"].clone(),
        ),
    };
    let document = redact_sensitive_text(&document);
    let offset = arguments.offset.unwrap_or(0);
    anyhow::ensure!(
        offset <= document.len() && document.is_char_boundary(offset),
        "session_history offset must be a next_offset from a previous page"
    );
    let end =
        document.floor_char_boundary(offset.saturating_add(GET_PAGE_BYTES).min(document.len()));
    let complete = end == document.len();
    let mut value = json!({
        "event_id": event_id,
        "type": record.event_type,
        "text": &document[offset..end],
        "offset": offset,
        "complete": complete,
        "next_offset": (!complete).then_some(end),
    });
    if !origin.is_null() {
        value["origin"] = origin;
    }
    if !result_status.is_null() {
        value["result_status"] = result_status;
    }
    Ok(value)
}
