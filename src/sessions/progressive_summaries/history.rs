//! Read-only lookup of PSM summaries and the saved records behind them.
//! Never repairs or locks the sidecar; a partial tail from an active append is skipped.
use super::{Batch, MAX_RECORD_BYTES, MAX_SCAN_BYTES, MAX_SCAN_RECORDS, MAX_SIDECAR_BYTES};
use crate::{
    cancellation::AgentCancellation,
    persistence::read_regular_file_bounded,
    protection::prompt_injection::{
        RecordedAssessments, WITHHELD_TOOL_OUTPUT_NOTICE, replay_projection,
    },
    sessions::{SessionEvent, SessionEventKind},
};
use serde_json::Value;
use std::{
    io::{BufRead, BufReader, Read},
    path::Path,
};

pub(crate) struct SummaryEntry {
    pub(crate) event_id: String,
    pub(crate) event_type: String,
    pub(crate) summary: String,
    pub(crate) response_id: Option<String>,
}

pub(crate) struct SavedRecord {
    pub(crate) event_type: String,
    pub(crate) payload: Value,
    pub(crate) result: Option<SavedResult>,
}

pub(crate) struct SavedResult {
    pub(crate) success: bool,
    /// Content after the saved prompt-injection decision; never reassessed.
    pub(crate) content: String,
    pub(crate) withheld: bool,
}

pub(crate) enum Lookup {
    Found(SavedRecord),
    NotFound,
    ScanLimitExceeded,
}

/// Sidecar entries in write order, oldest first.
pub(crate) fn list_entries(
    session_path: &Path,
    session_id: &str,
) -> anyhow::Result<Vec<SummaryEntry>> {
    let root = session_path
        .parent()
        .ok_or_else(|| anyhow::anyhow!("session root missing"))?;
    let Some(file) =
        crate::sessions::store::open_existing_named(root, &format!("{session_id}.psm.ndjson"))?
    else {
        anyhow::bail!(
            "no progressive session summaries exist for this session; enable progressive session maintenance to record them"
        );
    };
    let bytes = read_regular_file_bounded(&file, MAX_SIDECAR_BYTES)?;
    let complete = bytes
        .iter()
        .rposition(|byte| *byte == b'\n')
        .map_or(0, |index| index + 1);
    let mut entries = Vec::new();
    for line in bytes[..complete]
        .split(|byte| *byte == b'\n')
        .filter(|line| !line.is_empty())
    {
        let batch: Batch = serde_json::from_slice(line)?;
        anyhow::ensure!(batch.schema_version == 1, "unsupported PSM sidecar version");
        entries.extend(batch.entries.into_iter().map(|entry| SummaryEntry {
            event_id: entry.event_id,
            event_type: entry.event_type,
            summary: entry.summary,
            response_id: entry.response_id,
        }));
    }
    Ok(entries)
}

/// Finds a summarized record and, when requested, its tool result. Only events
/// with a PSM entry are retrievable.
pub(crate) fn find_record(
    session_path: &Path,
    session_id: &str,
    event_id: &str,
    include_result: bool,
    cancellation: &AgentCancellation,
) -> anyhow::Result<Lookup> {
    let entries = list_entries(session_path, session_id)?;
    let Some(entry) = entries.iter().find(|entry| entry.event_id == event_id) else {
        return Ok(Lookup::NotFound);
    };
    let response_id = entry
        .response_id
        .as_deref()
        .filter(|_| include_result && entry.event_type == "tool_call");
    // A compaction between opening the archive list and the active file can
    // move a record out of view; one rescan sees the new archive.
    for _ in 0..2 {
        match scan(
            session_path,
            session_id,
            event_id,
            response_id,
            cancellation,
        )? {
            Scan::Found(record) => return Ok(Lookup::Found(record)),
            Scan::LimitExceeded => return Ok(Lookup::ScanLimitExceeded),
            Scan::Missing => {}
        }
    }
    Ok(Lookup::NotFound)
}

enum Scan {
    Found(SavedRecord),
    Missing,
    LimitExceeded,
}

enum AssessmentWait {
    ByResultId(String),
    /// Older pending records pair only with the next record.
    NextRecord,
}

fn scan(
    session_path: &Path,
    session_id: &str,
    event_id: &str,
    response_id: Option<&str>,
    cancellation: &AgentCancellation,
) -> anyhow::Result<Scan> {
    let mut found: Option<SessionEvent> = None;
    let mut result: Option<SessionEvent> = None;
    let mut assessment: Option<SessionEvent> = None;
    let mut waiting: Option<AssessmentWait> = None;
    let mut scanned_bytes = 0u64;
    let mut scanned_records = 0usize;
    'files: for file in super::source_files(session_path, session_id)? {
        let len = file.metadata()?.len();
        let mut reader = BufReader::new(file.take(len));
        loop {
            cancellation.check()?;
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
            if count > MAX_RECORD_BYTES
                || scanned_bytes > MAX_SCAN_BYTES
                || scanned_records > MAX_SCAN_RECORDS
            {
                return Ok(Scan::LimitExceeded);
            }
            if line.last() != Some(&b'\n') {
                // Uncommitted tail of an append in progress.
                break;
            }
            let event: SessionEvent = serde_json::from_slice(&line)?;
            anyhow::ensure!(
                event.session_id == session_id,
                "session history record belongs to another session"
            );
            if let Some(wait) = &waiting {
                let is_assessment = event.kind() == Some(SessionEventKind::ToolResultAssessment);
                let matches = is_assessment
                    && match wait {
                        AssessmentWait::NextRecord => true,
                        AssessmentWait::ByResultId(id) => {
                            event.payload["prompt_injection_protection"]["result_id"].as_str()
                                == Some(id)
                        }
                    };
                if matches || matches!(wait, AssessmentWait::NextRecord) {
                    // Strict pairing: a non-assessment next record leaves the initial decision.
                    waiting = None;
                }
                if matches {
                    assessment = Some(event);
                    if found.is_some() {
                        break 'files;
                    }
                    continue;
                }
            }
            // First occurrence wins; compaction copies records forward.
            let id = event.event_id.as_deref();
            if found.is_none() && id == Some(event_id) {
                found = Some(event);
            } else if result.is_none() && response_id.is_some() && id == response_id {
                let initial = &event.payload["result"]["metadata"]["prompt_injection_protection"];
                if initial["action"].as_str() == Some("pending") {
                    waiting = Some(match initial["result_id"].as_str() {
                        Some(id) => AssessmentWait::ByResultId(id.to_owned()),
                        None => AssessmentWait::NextRecord,
                    });
                }
                result = Some(event);
            }
            if found.is_some() && waiting.is_none() && (response_id.is_none() || result.is_some()) {
                break 'files;
            }
        }
    }
    let Some(event) = found else {
        return Ok(Scan::Missing);
    };
    Ok(Scan::Found(SavedRecord {
        event_type: event.event_type,
        payload: event.payload,
        result: result.map(|result| protected_result(result, assessment)),
    }))
}

/// Applies the saved decision exactly as history replay does.
fn protected_result(result: SessionEvent, assessment: Option<SessionEvent>) -> SavedResult {
    let events: Vec<SessionEvent> = std::iter::once(result).chain(assessment).collect();
    let decision = RecordedAssessments::new(&events).for_result(0);
    let saved = &events[0].payload["result"];
    let raw = match saved.get("content").or_else(|| saved.get("output")) {
        Some(Value::String(text)) => text.clone(),
        Some(value) => value.to_string(),
        None => String::new(),
    };
    let protected = replay_projection(&raw, decision);
    SavedResult {
        success: saved["success"].as_bool().unwrap_or(false),
        withheld: protected.as_deref() == Some(WITHHELD_TOOL_OUTPUT_NOTICE),
        content: protected.unwrap_or(raw),
    }
}
