//! Append-only passive summaries; never used for replay or compaction.
//! Entries derive from saved session records; no provider request is made.
pub(crate) mod history;
mod status;
use super::{Session, SessionEvent};
use crate::{
    persistence::{CrossProcessFileLock, read_regular_file_bounded},
    progressive_session_maintenance::{Trigger, is_tracked},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
pub(crate) use status::{Stage, Status};
use std::{
    collections::HashSet,
    fs::File,
    io::{BufRead, BufReader, Read},
};

const MAX_RECORD_BYTES: usize = 8 * 1024 * 1024;
const MAX_SIDECAR_BYTES: u64 = 64 * 1024 * 1024;
const MAX_SCAN_BYTES: u64 = 512 * 1024 * 1024;
const MAX_SCAN_RECORDS: usize = 1_000_000;
const MAX_BATCH_RECORDS: usize = 1000;
const MAX_EXACT_TEXT_CHARS: usize = 240;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    event_id: String,
    #[serde(rename = "type")]
    event_type: String,
    summary: String,
    response_id: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct Batch {
    schema_version: u8,
    source_event_ids: Vec<String>,
    entries: Vec<Entry>,
}

struct Record {
    event: SessionEvent,
    turn: usize,
    // A terminal status allows a failed/cancelled call to have no response.
    turn_ended: bool,
}

/// Returns whether a scheduled batch is waiting for an in-flight tool response.
pub(crate) fn maintain(
    session: &Session,
    trigger: &Trigger,
    status: &mut Status,
) -> anyhow::Result<bool> {
    let root = session
        .path()
        .parent()
        .ok_or_else(|| anyhow::anyhow!("session root missing"))?;
    super::store::prepare_session_root(root)?;
    let name = format!("{}.psm.ndjson", session.id());
    let path = root.join(&name);
    status.stage(Stage::WaitingForLock);
    let _guard = CrossProcessFileLock::acquire(&path)?;
    status.stage(Stage::ReadingSummaries);
    let acknowledged = read_acknowledged(root, &name)?;
    status.stage(Stage::ReadingHistory);
    let records = collect_records(session, trigger, &acknowledged)?;
    status.pending(records.len());
    let mut start = 0;
    while start < records.len() {
        let mut end = records.len().min(start + MAX_BATCH_RECORDS);
        // Never commit a call without a response that may still arrive. Keep the
        // entire suffix for the next trigger, even across a count boundary.
        while end > start {
            let incomplete = records[start..end].iter().position(|record| {
                record.event.event_type == "tool_call"
                    && find_tool_result(record, &records[start..end]).is_none()
                    && (!record.turn_ended || find_tool_result(record, &records).is_some())
            });
            match incomplete {
                Some(index) => end = start + index,
                None => break,
            }
        }
        if end == start {
            anyhow::ensure!(
                find_tool_result(&records[start], &records).is_none(),
                "PSM call/response span exceeds batch limits"
            );
            return Ok(true);
        }
        let pending = &records[start..end];
        status.batch(pending.len());
        let batch = Batch {
            schema_version: 1,
            source_event_ids: pending
                .iter()
                .filter_map(|record| record.event.event_id.clone())
                .collect(),
            entries: summarize_batch(pending),
        };
        let mut line = serde_json::to_vec(&batch)?;
        status.stage(Stage::WritingSummaries);
        line.push(b'\n');
        let mut file = super::store::open_append_named(root, &name)?;
        let previous_len = file.metadata()?.len();
        anyhow::ensure!(
            previous_len + line.len() as u64 <= MAX_SIDECAR_BYTES,
            "PSM sidecar exceeds size limit"
        );
        super::write::append_event_line_durably(&mut file, &line, previous_len)?;
        crate::persistence::sync_parent_dir(root)?;
        status.saved(pending.len());
        start = end;
    }
    Ok(false)
}

fn read_acknowledged(root: &std::path::Path, name: &str) -> anyhow::Result<HashSet<String>> {
    let Some(file) = super::store::open_existing_named(root, name)? else {
        return Ok(HashSet::new());
    };
    let bytes = read_regular_file_bounded(&file, MAX_SIDECAR_BYTES)?;
    let complete = bytes
        .iter()
        .rposition(|byte| *byte == b'\n')
        .map_or(0, |index| index + 1);
    if complete != bytes.len() {
        // A process killed during an append leaves an uncommitted tail, never a
        // successful cursor. Repair only that tail under the sidecar lock.
        let file = super::store::open_append_named(root, name)?;
        file.set_len(complete as u64)?;
        file.sync_all()?;
    }
    let mut ids = HashSet::new();
    for line in bytes[..complete]
        .split(|byte| *byte == b'\n')
        .filter(|line| !line.is_empty())
    {
        let batch: Batch = serde_json::from_slice(line)?;
        anyhow::ensure!(batch.schema_version == 1, "unsupported PSM sidecar version");
        ids.extend(batch.source_event_ids);
    }
    Ok(ids)
}

fn source_files(session_path: &std::path::Path, session_id: &str) -> anyhow::Result<Vec<File>> {
    // Hold append/rotation lock only while opening immutable archives and the
    // current inode. No history scan holds a session write lock.
    let append_lock = super::write::session_append_lock(session_path)?;
    let _guard = append_lock
        .lock()
        .map_err(|_| anyhow::anyhow!("session append lock poisoned"))?;
    let _file_guard = CrossProcessFileLock::acquire(session_path)?;
    let root = session_path
        .parent()
        .ok_or_else(|| anyhow::anyhow!("session root missing"))?;
    let history_parent = root.join(".history");
    let mut files = Vec::new();
    if history_parent.try_exists()? {
        super::store::prepare_session_root(&history_parent)?;
        let history = history_parent.join(session_id);
        if history.try_exists()? {
            super::store::prepare_session_root(&history)?;
            let mut generations = Vec::new();
            for (index, entry) in std::fs::read_dir(&history)?.take(129).enumerate() {
                anyhow::ensure!(index < 128, "too many PSM history directory entries");
                let entry = entry?;
                if let Some(generation) = entry
                    .file_name()
                    .to_str()
                    .and_then(|name| name.strip_suffix(".jsonl"))
                    .and_then(|name| name.parse::<u64>().ok())
                {
                    generations.push(generation);
                }
            }
            generations.sort_unstable();
            for generation in generations {
                if let Some(file) =
                    super::store::open_existing_named(&history, &format!("{generation}.jsonl"))?
                {
                    files.push(file);
                }
            }
        }
    }
    if let Some(file) = super::store::open_existing_primary(root, session_id)? {
        files.push(file);
    }
    Ok(files)
}

fn collect_records(
    session: &Session,
    trigger: &Trigger,
    acknowledged: &HashSet<String>,
) -> anyhow::Result<Vec<Record>> {
    let mut seen = HashSet::new();
    let mut records: Vec<Record> = Vec::new();
    let mut scanned_bytes = 0;
    let mut retained_bytes = 0;
    let mut scanned_records = 0;
    let mut turn_start = 0;
    let mut turn = 0;
    for file in source_files(session.path(), session.id())? {
        // Read only the captured length; concurrent appends belong to a later trigger.
        let len = file.metadata()?.len();
        let mut reader = BufReader::new(file.take(len));
        loop {
            let mut line = Vec::new();
            let count = reader
                .by_ref()
                .take(MAX_RECORD_BYTES as u64 + 1)
                .read_until(b'\n', &mut line)?;
            if count == 0 {
                break;
            }
            scanned_bytes += count as u64;
            scanned_records += 1;
            anyhow::ensure!(
                count <= MAX_RECORD_BYTES
                    && scanned_bytes <= MAX_SCAN_BYTES
                    && scanned_records <= MAX_SCAN_RECORDS,
                "PSM history scan exceeds limits"
            );
            anyhow::ensure!(
                line.last() == Some(&b'\n'),
                "incomplete session record during PSM scan"
            );
            let event: SessionEvent = serde_json::from_slice(&line)?;
            anyhow::ensure!(
                event.session_id == session.id(),
                "PSM source session mismatch"
            );
            let Some(id) = event.event_id.as_ref() else {
                continue;
            };
            let through = id == &trigger.through_event_id;
            if seen.insert(id.clone()) {
                if (event.event_type == "turn_status"
                    && event.payload["status"]
                        .as_str()
                        .is_some_and(|status| status != "incomplete"))
                    || (event.event_type == "user_input"
                        && event.payload["origin"]
                            .as_str()
                            .is_none_or(|origin| matches!(origin, "user" | "service")))
                {
                    for record in &mut records[turn_start..] {
                        record.turn_ended = true;
                    }
                    turn_start = records.len();
                    turn += 1;
                }
                if is_tracked(&event.event_type) && !acknowledged.contains(id) {
                    retained_bytes += line.len();
                    anyhow::ensure!(
                        retained_bytes <= 64 * 1024 * 1024,
                        "PSM pending records exceed memory limit"
                    );
                    records.push(Record {
                        event,
                        turn,
                        turn_ended: false,
                    });
                }
            }
            if through {
                if trigger.turn_ended {
                    for record in &mut records[turn_start..] {
                        record.turn_ended = true;
                    }
                }
                return Ok(records);
            }
        }
    }
    anyhow::bail!("PSM trigger record not found in session history")
}

fn find_tool_result<'a>(call: &Record, records: &'a [Record]) -> Option<&'a Record> {
    let call_id = call.event.payload["id"].as_str()?;
    let call_index = records
        .iter()
        .position(|record| record.event.event_id == call.event.event_id)?;
    records[call_index + 1..]
        .iter()
        .take_while(|record| record.turn == call.turn)
        .find(|record| {
            record.event.event_type == "tool_result"
                && record.event.payload["call_id"].as_str() == Some(call_id)
        })
}

/// Tool results supply evidence for their call and never produce their own entry.
fn summarize_batch(records: &[Record]) -> Vec<Entry> {
    records
        .iter()
        .filter(|record| record.event.event_type != "tool_result")
        .filter_map(|record| {
            let payload = &record.event.payload;
            let (summary, response_id) = if record.event.event_type == "tool_call" {
                let result = find_tool_result(record, records);
                (
                    summarize_tool_call(payload, result.map(|result| &result.event.payload)),
                    result.and_then(|result| result.event.event_id.clone()),
                )
            } else {
                (
                    summarize_text(payload["text"].as_str().unwrap_or_default()),
                    None,
                )
            };
            Some(Entry {
                event_id: record.event.event_id.clone()?,
                event_type: record.event.event_type.clone(),
                summary: crate::output::redact_sensitive_text(&summary),
                response_id,
            })
        })
        .collect()
}

fn summarize_text(text: &str) -> String {
    if text.chars().count() <= MAX_EXACT_TEXT_CHARS {
        text.to_owned()
    } else {
        clip_at_sentence(text, MAX_EXACT_TEXT_CHARS)
    }
}

/// Collapses whitespace and cuts at the last sentence end in the later half of the limit.
fn clip_at_sentence(text: &str, limit: usize) -> String {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.chars().count() <= limit {
        return text;
    }
    let cut: String = text.chars().take(limit).collect();
    let end = cut
        .char_indices()
        .rev()
        .find(|(index, character)| {
            matches!(character, '.' | '?' | '!') && cut[index + 1..].starts_with(' ')
        })
        .map(|(index, _)| index + 1)
        .filter(|end| *end > cut.len() / 2)
        .unwrap_or_else(|| cut.trim_end().len());
    format!("{} …", &cut[..end])
}

/// Formats "tool: intent → outcome" from the call arguments and its result record.
fn summarize_tool_call(call: &Value, result: Option<&Value>) -> String {
    let tool = call["name"].as_str().unwrap_or("unknown tool");
    let parsed_arguments;
    let arguments = match &call["arguments"] {
        Value::String(text) => {
            parsed_arguments = serde_json::from_str(text).unwrap_or(Value::Null);
            &parsed_arguments
        }
        arguments => arguments,
    };
    // Built-in calls carry intent; the fallbacks cover MCP and legacy calls.
    let action = ["intent", "command", "path", "pattern", "action"]
        .into_iter()
        .find_map(|key| {
            arguments[key]
                .as_str()
                .filter(|text| !text.trim().is_empty())
        })
        .map_or_else(
            || "no stated intent".to_owned(),
            |text| clip_at_sentence(text, 240),
        );
    let outcome = result.map_or_else(
        || "no result recorded".to_owned(),
        |result| summarize_tool_outcome(tool, &result["result"]),
    );
    format!("{tool}: {action} → {outcome}")
}

fn summarize_tool_outcome(tool: &str, result: &Value) -> String {
    if result["success"].as_bool() == Some(false) {
        let content = match &result["content"] {
            Value::String(text) => text.clone(),
            content => content.to_string(),
        };
        // Only the initial decision is in this batch; a pending or non-allow
        // decision never lets failure text into the summary.
        let protection = &result["metadata"]["prompt_injection_protection"];
        if crate::protection::prompt_injection::replay_projection(&content, protection)
            .is_some_and(|projected| projected != content)
        {
            return "failed: output not shown (prompt-injection protection)".to_owned();
        }
        // Code Mode failures wrap their message in a JSON object.
        let error = serde_json::from_str::<Value>(&content)
            .ok()
            .and_then(|content| content["error"].as_str().map(str::to_owned))
            .unwrap_or(content);
        return format!("failed: {}", clip_at_sentence(&error, 240));
    }
    let metadata = &result["metadata"];
    let field = |key: &str| match &metadata[key] {
        Value::String(text) => text.clone(),
        Value::Null => "?".to_owned(),
        value => value.to_string(),
    };
    match tool {
        "bash" if metadata["timed_out"].as_bool() == Some(true) => "timed out".to_owned(),
        "bash" => format!("exit {}", field("exit_code")),
        "bash_job" => match metadata["exit_code"].as_i64() {
            Some(code) => format!("job {}, exit {code}", field("status")),
            None => format!("job {}", field("status")),
        },
        "read" => format!("{} of {} files read", field("succeeded"), field("files")),
        "grep" => format!("{} files matched", field("files_with_matches")),
        "edit" | "hash_edit" => format!(
            "{} +{} -{}",
            field("path"),
            field("added"),
            field("removed")
        ),
        "write" => format!("wrote {} bytes to {}", field("bytes"), field("path")),
        "view_image" => format!("viewed {}", field("path")),
        "listen_audio" => format!("listened to {}", field("path")),
        "magi_control" => match metadata["percentage"].as_u64() {
            Some(percentage) => format!("{} {percentage}%", field("action")),
            None => field("action"),
        },
        "code_mode" => summarize_code_mode_outcome(&metadata["code_mode_execution"]),
        _ => "succeeded".to_owned(),
    }
}

fn summarize_code_mode_outcome(execution: &Value) -> String {
    let actions = execution["actions"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    if actions.is_empty() {
        return "succeeded with no inner calls".to_owned();
    }
    let mut tool_counts: Vec<(&str, usize)> = Vec::new();
    for action in actions {
        let tool = action["tool"].as_str().unwrap_or("unknown");
        match tool_counts.iter_mut().find(|(name, _)| *name == tool) {
            Some((_, count)) => *count += 1,
            None => tool_counts.push((tool, 1)),
        }
    }
    let tools = tool_counts
        .iter()
        .map(|(tool, count)| match count {
            1 => (*tool).to_owned(),
            count => format!("{tool}×{count}"),
        })
        .collect::<Vec<_>>()
        .join(", ");
    let failed = actions
        .iter()
        .filter(|action| action["success"].as_bool() != Some(true))
        .count();
    let noun = if actions.len() == 1 { "call" } else { "calls" };
    let mut outcome = format!("{} inner {noun} ({tools}), {failed} failed", actions.len());
    if let Some(changed) = execution["changed_path_count"]
        .as_u64()
        .filter(|changed| *changed > 0)
    {
        outcome.push_str(&format!(", {changed} paths changed"));
    }
    outcome
}
