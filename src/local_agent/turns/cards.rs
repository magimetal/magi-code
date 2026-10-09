//! Run-scoped rich activity state. Only selected wire cards survive each input event.
use super::{RunFailure, sink::Events};
use crate::{
    local_agent::tool_cards::{
        self, CARDS_PER_RUN, CORE_BYTES, OPTIONAL_BYTES, OPTIONAL_SNAPSHOTS, RETAINED_BYTES,
    },
    output::{ActivityEvent, ActivityKind, ActivityStatus, ToolActivityDetail},
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};

struct PendingTaskTelemetry {
    parent: String,
    task: crate::output::tool_card::TaskTelemetry,
    persistence: String,
}
impl PendingTaskTelemetry {
    fn bytes(&self) -> usize {
        self.parent.len()
            + self.persistence.len()
            + serde_json::to_vec(&self.task)
                .expect("task telemetry")
                .len()
    }
}

struct Entry {
    id: String,
    kind: &'static str,
    name: String,
    parent: Option<String>,
    task: bool,
    task_total: Option<usize>,
    task_telemetry: Option<crate::output::tool_card::TaskTelemetry>,
    finished: bool,
    result_outcome: Option<String>,
    card: Value,
    last: Option<[u8; 32]>,
    terminal_sent: bool,
    awaiting_detail: bool,
    protection_tool_name: Option<&'static str>,
    bash_notice_state: tool_cards::BashNoticeState,
}
#[derive(Default)]
pub(super) struct Cards {
    entries: Vec<Entry>,
    indices: HashMap<String, usize>,
    excluded: HashSet<String>,
    pending_tasks: HashMap<String, PendingTaskTelemetry>,
    optional_bytes: usize,
    optional_snapshots: usize,
    retained_bytes: usize,
    closed: bool,
}
impl Cards {
    pub(super) fn project(&mut self, events: &Events, event: ActivityEvent) -> anyhow::Result<()> {
        if self.closed {
            return Ok(());
        }
        let (index, authoritative) = match event {
            ActivityEvent::Started {
                id,
                parent_id,
                kind,
                status,
                metadata,
                ..
            } => {
                if let Some(&index) = self.indices.get(id.as_str()) {
                    let entry = &mut self.entries[index];
                    if !entry.finished
                        && let Some(task) = &mut entry.task_telemetry
                    {
                        task.metadata(&metadata);
                        let previous = tool_cards::bytes(&entry.card);
                        tool_cards::project_task_telemetry(&mut entry.card, task, "not_confirmed");
                        self.retained_bytes =
                            self.retained_bytes - previous + tool_cards::bytes(&entry.card);
                        self.emit(events, index, false)?;
                    }
                    return Ok(());
                }
                if self.excluded.contains(id.as_str()) {
                    return Ok(());
                }
                if id.as_str().len() > 1024
                    || parent_id
                        .as_ref()
                        .is_some_and(|id| id.as_str().len() > 1024)
                {
                    return Err(RunFailure("content_limit").into());
                }
                let kind_name = match kind {
                    ActivityKind::Tool => "tool",
                    ActivityKind::SubagentBatch | ActivityKind::SubagentTask => "subagent",
                    ActivityKind::Compaction => "compaction",
                    _ => {
                        if self.excluded.len() == CARDS_PER_RUN {
                            return Err(RunFailure("content_limit").into());
                        }
                        self.excluded.insert(id.0);
                        let related = self.refresh_hierarchy(None);
                        return self.emit_related(events, self.entries.len(), related);
                    }
                };
                if self.entries.len() == CARDS_PER_RUN {
                    return Err(RunFailure("content_limit").into());
                }
                let index = self.entries.len();
                let public_id = uuid::Uuid::new_v4().to_string();
                let task_telemetry = (kind == ActivityKind::SubagentTask).then(|| {
                    let mut task = crate::output::tool_card::TaskTelemetry::new(0);
                    task.scoped_id = Some(id.0.clone());
                    task.metadata(&metadata);
                    task.outcome = Some("running".into());
                    task
                });
                let internal_id = id.0.clone();
                self.indices.insert(id.0, index);
                let mut card = tool_cards::initial_card(&public_id, kind_name == "subagent");
                if kind_name == "subagent" {
                    let task = crate::output::tool_card::project_task(
                        &crate::output::tool_card::TaskFacts {
                            label: &metadata.label,
                            intent: None,
                            status: Some(status),
                            fields: &metadata.fields,
                            failure: None,
                            usage: None,
                            live_tail: &[],
                        },
                    );
                    card["title"] = json!(task.label);
                    tool_cards::bound_card(&mut card);
                }
                if let Some(task) = &task_telemetry {
                    tool_cards::project_task_telemetry(&mut card, task, "not_confirmed");
                }
                self.release_optional_detail(tool_cards::bytes(&card))?;
                self.retained_bytes += tool_cards::bytes(&card);
                self.entries.push(Entry {
                    id: public_id,
                    kind: kind_name,
                    name: super::sink::summary_text(&metadata.label),
                    parent: parent_id.map(|id| id.0),
                    task: kind == ActivityKind::SubagentTask,
                    task_total: None,
                    task_telemetry,
                    finished: false,
                    result_outcome: None,
                    card,
                    last: None,
                    terminal_sent: false,
                    awaiting_detail: false,
                    protection_tool_name: None,
                    bash_notice_state: tool_cards::BashNoticeState::default(),
                });
                if let Some(pending) = self.pending_tasks.remove(&internal_id) {
                    self.retained_bytes -= internal_id.len() + pending.bytes();
                    if self.entries[index].task
                        && self.entries[index].parent.as_deref() == Some(&pending.parent)
                    {
                        self.apply_task_telemetry(index, &pending.task, &pending.persistence);
                    }
                }
                self.base(events, index, "started")?;
                // Resolve children that arrived first; never guess ancestry from slash paths.
                let related = self.refresh_hierarchy(None);
                self.emit(events, index, true)?;
                self.emit_related(events, index, related)?;
                return Ok(());
            }
            ActivityEvent::Finished {
                id,
                status,
                metadata,
            } => {
                let Some(&index) = self.indices.get(id.as_str()) else {
                    return Ok(());
                };
                if self.entries[index].finished {
                    return Ok(());
                }
                let entry = &mut self.entries[index];
                let previous = tool_cards::bytes(&entry.card);
                entry.finished = true;
                // A failed base event can precede detail that identifies observed cancellation.
                // Hold its first final snapshot until that detail or run drain, never revise outcome.
                entry.awaiting_detail = entry.kind == "tool"
                    && status == ActivityStatus::Failed
                    && entry.result_outcome.is_none();
                entry.card["state"] = json!("finished");
                entry.card["outcome"] = json!(
                    entry
                        .result_outcome
                        .as_deref()
                        .or_else(|| tool_cards::outcome(status))
                        .unwrap_or("unknown")
                );
                if let Some(mut task) = entry.task_telemetry.take() {
                    task.outcome = entry.card["outcome"].as_str().map(str::to_owned);
                    if let Some(metadata) = metadata {
                        task.metadata(&metadata);
                    }
                    if task.outcome.as_deref() == Some("unknown") {
                        entry.card["outcome"] = json!("unknown");
                    }
                    tool_cards::project_task_telemetry(&mut entry.card, &task, "not_confirmed");
                }
                self.retained_bytes =
                    self.retained_bytes - previous + tool_cards::bytes(&entry.card);
                self.base(
                    events,
                    index,
                    if status == ActivityStatus::Success {
                        "completed"
                    } else {
                        "failed"
                    },
                )?;
                (index, true)
            }
            ActivityEvent::ToolStartedDetail { id, detail }
            | ActivityEvent::ToolResultDetail { id, detail } => {
                let Some(&index) = self.indices.get(id.as_str()) else {
                    return Ok(());
                };
                // A repeated pending detail cannot replace the selected terminal detail.
                if (self.entries[index].finished || self.entries[index].result_outcome.is_some())
                    && tool_cards::outcome(detail.status).is_none()
                {
                    return Ok(());
                }
                let entry = &mut self.entries[index];
                let prior_bytes = tool_cards::bytes(&entry.card);
                let previous_changes = entry.card["changes"].clone();
                let previous_protection = entry.card["metadata"]["public_protection"].clone();
                let previous_execution = tool_cards::execution_core_facts(&entry.card);
                if entry.awaiting_detail {
                    entry.card["outcome"] = Value::Null;
                }
                entry.protection_tool_name =
                    crate::tools::ToolCapability::from_dispatch_name(&detail.tool_name)
                        .map(crate::tools::ToolCapability::canonical_name)
                        .or_else(|| {
                            (detail.tool_name.as_ref() == crate::code_mode::TOOL_NAME)
                                .then_some(crate::code_mode::TOOL_NAME)
                        });
                if entry.protection_tool_name == Some("subagents") {
                    entry.task_total = detail.params["tasks"]
                        .as_array()
                        .filter(|tasks| tasks.len() <= crate::subagents::MAX_SUBAGENT_TASKS)
                        .map(Vec::len);
                }
                tool_cards::project_detail(
                    &mut entry.card,
                    &detail,
                    !entry.terminal_sent,
                    &mut entry.bash_notice_state,
                );
                if !entry.finished {
                    if let Some(outcome) = entry.card["outcome"].as_str() {
                        entry.result_outcome = Some(outcome.to_owned());
                    }
                    entry.card["outcome"] = Value::Null;
                }
                entry.awaiting_detail = false;
                let authoritative = entry.card["changes"] != previous_changes
                    || entry.card["metadata"]["public_protection"]["decision"]
                        != previous_protection["decision"]
                    || tool_cards::execution_core_facts(&entry.card) != previous_execution;
                self.retained_bytes =
                    self.retained_bytes - prior_bytes + tool_cards::bytes(&entry.card);
                if detail.tool_name.as_ref() == "subagents"
                    && let Some(report) =
                        crate::output::tool_card::TaskBatchTelemetry::parse_for_tasks(
                            &detail.metadata["subagent_telemetry"],
                            &detail.params,
                        )
                        .filter(|report| report.matches_parent(&id))
                {
                    let persistence = match detail.metadata["telemetry_persistence"].as_str() {
                        Some("recorded") => "recorded",
                        Some("unavailable") => "unavailable",
                        _ => "not_confirmed",
                    };
                    for task in report.tasks {
                        let task_id = task.scoped_id.clone().expect("validated task identity");
                        if let Some(&child) = self.indices.get(&task_id) {
                            if self.entries[child].task
                                && self.entries[child].parent.as_deref() == Some(id.as_str())
                            {
                                self.apply_task_telemetry(child, &task, persistence);
                                self.emit(events, child, true)?;
                            }
                        } else {
                            let pending = PendingTaskTelemetry {
                                parent: id.0.clone(),
                                task,
                                persistence: persistence.into(),
                            };
                            if let Some(previous) = self.pending_tasks.remove(&task_id) {
                                self.retained_bytes -= task_id.len() + previous.bytes();
                            }
                            if self.pending_tasks.len() == CARDS_PER_RUN {
                                return Err(RunFailure("content_limit").into());
                            }
                            let bytes = task_id.len() + pending.bytes();
                            self.release_optional_detail(bytes)?;
                            self.retained_bytes += bytes;
                            self.pending_tasks.insert(task_id, pending);
                        }
                    }
                }
                (index, authoritative)
            }
            ActivityEvent::ToolMetadata { id, metadata } => {
                let Some(&index) = self.indices.get(id.as_str()) else {
                    return Ok(());
                };
                if self.entries[index].protection_tool_name == Some("subagents")
                    && !self.entries[index].finished
                    && let Some(report) = crate::output::tool_card::TaskBatchTelemetry::parse(
                        &metadata["subagent_telemetry"],
                    )
                    .filter(|report| {
                        report.matches_parent(&id)
                            && Some(report.tasks.len()) == self.entries[index].task_total
                    })
                {
                    let entry = &mut self.entries[index];
                    let previous = tool_cards::bytes(&entry.card);
                    entry.card["blocks"]
                        .as_array_mut()
                        .unwrap()
                        .retain(|block| {
                            !block["rows"].as_array().is_some_and(|rows| {
                                rows.iter().any(|row| row["label"] == "Tasks total")
                            })
                        });
                    entry.card["blocks"]
                        .as_array_mut()
                        .unwrap()
                        .insert(0, tool_cards::block(&report.block()));
                    tool_cards::bound_card(&mut entry.card);
                    self.retained_bytes =
                        self.retained_bytes - previous + tool_cards::bytes(&entry.card);
                    self.emit(events, index, true)?;
                    return Ok(());
                }
                let entry = &mut self.entries[index];
                // Metadata is ephemeral. Merge selected notices/decision without erasing result blocks.
                let detail = ToolActivityDetail {
                    tool_name: entry.protection_tool_name.unwrap_or("tool").into(),
                    label: "Tool".into(),
                    params: json!({}),
                    metadata,
                    status: ActivityStatus::Running,
                    output: "".into(),
                    applied_diff: None,
                    resource_report: None,
                };
                let mut selected = tool_cards::initial_card(&entry.id, false);
                tool_cards::project_detail(
                    &mut selected,
                    &detail,
                    false,
                    &mut tool_cards::BashNoticeState::default(),
                );
                let protection = &selected["metadata"]["public_protection"];
                let notices = crate::output::tool_card::bash_notices(Some(&detail));
                let has_notices = entry.protection_tool_name == Some("bash")
                    && (notices.rows.iter().any(|notice| notice.value.is_some())
                        || notices.unsupported_notices > 0
                        || protection["decision"] != "not_reported");
                if protection["decision"] == "not_reported" && !has_notices {
                    return Ok(());
                }
                let previous = tool_cards::bytes(&entry.card);
                let previous_protection = entry.card["metadata"]["public_protection"].clone();
                if protection["decision"] != "not_reported"
                    && (entry.protection_tool_name != Some("bash")
                        || protection["decision"] == "blocked")
                {
                    entry.card["metadata"]["public_protection"] = protection.clone();
                }
                if has_notices {
                    tool_cards::merge_bash_notices(
                        &mut entry.card,
                        &detail,
                        &mut entry.bash_notice_state,
                    );
                }
                let decision_changed = entry.card["metadata"]["public_protection"]["decision"]
                    != previous_protection["decision"];
                if let Some(omission) = selected["omissions"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|omission| omission["subject"] == "metadata")
                {
                    tool_cards::omit(
                        &mut entry.card,
                        "metadata",
                        omission["reason"].as_str().unwrap(),
                        None,
                    );
                }
                tool_cards::bound_card(&mut entry.card);
                self.retained_bytes =
                    self.retained_bytes - previous + tool_cards::bytes(&entry.card);
                (index, decision_changed)
            }
            ActivityEvent::UsageSnapshot { id, usage, .. } => {
                let Some(&index) = self.indices.get(id.as_str()) else {
                    return Ok(());
                };
                let entry = &mut self.entries[index];
                let Some(task) = &mut entry.task_telemetry else {
                    return Ok(());
                };
                task.usage = Some(usage);
                let previous = tool_cards::bytes(&entry.card);
                tool_cards::project_task_telemetry(&mut entry.card, task, "not_confirmed");
                self.retained_bytes =
                    self.retained_bytes - previous + tool_cards::bytes(&entry.card);
                (index, false)
            }
            // Unclassified previews can include reasoning; never export their text.
            ActivityEvent::Delta { .. }
            | ActivityEvent::FinalPreview { .. }
            | ActivityEvent::UsageUpdate { .. }
            | ActivityEvent::FastObservation { .. } => return Ok(()),
        };
        let related = self.refresh_hierarchy(Some(index));
        self.emit(events, index, authoritative)?;
        self.emit_related(events, index, related)
    }
    fn apply_task_telemetry(
        &mut self,
        index: usize,
        task: &crate::output::tool_card::TaskTelemetry,
        persistence: &str,
    ) {
        let entry = &mut self.entries[index];
        let previous = tool_cards::bytes(&entry.card);
        if let Some(outcome) = task
            .outcome
            .as_deref()
            .filter(|outcome| *outcome != "running")
        {
            entry.finished = true;
            entry.awaiting_detail = false;
            entry.result_outcome = Some(outcome.into());
            entry.card["state"] = json!("finished");
            entry.card["outcome"] = json!(outcome);
        }
        tool_cards::project_task_telemetry(&mut entry.card, task, persistence);
        entry.task_telemetry = (!entry.finished).then(|| task.clone());
        self.retained_bytes = self.retained_bytes - previous + tool_cards::bytes(&entry.card);
    }

    fn release_optional_detail(&mut self, required_bytes: usize) -> anyhow::Result<()> {
        // Future identities reserve delivery, not nonexistent retained cards.
        // Release already-delivered optional detail before admitting another core.
        for entry in &mut self.entries {
            if self.retained_bytes + required_bytes <= RETAINED_BYTES {
                return Ok(());
            }
            let previous = tool_cards::bytes(&entry.card);
            let mut core = entry.card.clone();
            tool_cards::make_core(&mut core, "budget_limit");
            let size = tool_cards::bytes(&core);
            if size > CORE_BYTES {
                return Err(RunFailure("content_limit").into());
            }
            if size < previous {
                entry.card = core;
                self.retained_bytes -= previous - size;
            }
        }
        if self.retained_bytes + required_bytes > RETAINED_BYTES {
            return Err(RunFailure("content_limit").into());
        }
        Ok(())
    }
    fn base(&self, events: &Events, index: usize, state: &str) -> anyhow::Result<()> {
        let entry = &self.entries[index];
        events.emit("activity", json!({"activity_id":entry.id,"kind":entry.kind,"state":state,"name":entry.name,"summary":state}), true)
    }
    fn refresh_hierarchy(&mut self, changed: Option<usize>) -> Vec<usize> {
        // Eight-edge walk also rejects cycles and parents arriving with excessive depth.
        let mut parents = Vec::with_capacity(self.entries.len());
        let mut tasks = Vec::with_capacity(self.entries.len());
        let mut ancestry_reasons = Vec::with_capacity(self.entries.len());
        for (index, entry) in self.entries.iter().enumerate() {
            let mut cursor = index;
            let mut path = vec![index];
            let mut task = entry.task.then(|| entry.id.clone());
            let mut valid = true;
            while let Some(parent) = self.entries[cursor]
                .parent
                .as_ref()
                .and_then(|parent| self.indices.get(parent))
                .copied()
            {
                if path.contains(&parent) || path.len() > 8 {
                    valid = false;
                    break;
                }
                path.push(parent);
                if task.is_none() && self.entries[parent].task {
                    task = Some(self.entries[parent].id.clone());
                }
                cursor = parent;
            }
            parents.push(if valid {
                entry
                    .parent
                    .as_ref()
                    .and_then(|parent| self.indices.get(parent))
                    .copied()
            } else {
                None
            });
            tasks.push(if valid { task } else { None });
            ancestry_reasons.push(if !valid {
                Some("size_limit")
            } else if entry
                .parent
                .as_ref()
                .is_some_and(|parent| self.excluded.contains(parent))
            {
                Some("unsupported_source")
            } else if entry.parent.is_some() && parents.last() == Some(&None) {
                Some("missing_source")
            } else {
                None
            });
        }
        let mut children = vec![Vec::new(); self.entries.len()];
        for (child, parent) in parents.iter().enumerate() {
            if let Some(parent) = parent {
                children[*parent].push(child);
            }
        }
        let mut related = Vec::new();
        for index in 0..self.entries.len() {
            if let Some(changed) = changed
                && index != changed
                && parents[changed] != Some(index)
            {
                continue;
            }
            related.push(index);
            let child_rows = children[index].iter().take(32).map(|&child_index| {
                let child = &self.entries[child_index];
                json!({"activity_id":child.id,"task_id":tasks[child_index],"title":child.card["title"],"state":child.card["state"],"outcome":child.card["outcome"],"changes":child.card["changes"]})
            }).collect::<Vec<_>>();
            let task_children = children[index]
                .iter()
                .filter(|&&child| self.entries[child].task)
                .copied()
                .collect::<Vec<_>>();
            let tasks_finished = task_children
                .iter()
                .filter(|&&child| self.entries[child].finished)
                .count();
            let parent_id = parents[index].map(|parent| self.entries[parent].id.clone());
            let entry = &mut self.entries[index];
            let previous = tool_cards::bytes(&entry.card);
            entry.card["parent_activity_id"] = json!(parent_id);
            entry.card["parent_state"] = json!(if entry.parent.is_none() {
                "root"
            } else if parents[index].is_some() {
                "available"
            } else if ancestry_reasons[index].is_some_and(|reason| reason != "missing_source") {
                "omitted"
            } else {
                "missing"
            });
            entry.card["task_id"] = json!(tasks[index]);
            entry.card["blocks"]
                .as_array_mut()
                .unwrap()
                .retain(|block| block["type"] != "children");
            if !child_rows.is_empty() {
                if entry.card["blocks"].as_array().unwrap().len() == 16 {
                    entry.card["blocks"].as_array_mut().unwrap().pop();
                    tool_cards::omit(&mut entry.card, "blocks", "size_limit", None);
                }
                entry.card["blocks"].as_array_mut().unwrap().push(
                    json!({"type":"children","children":child_rows,"total":children[index].len()}),
                );
                if children[index].len() > 32 {
                    tool_cards::omit(
                        &mut entry.card,
                        "children",
                        "size_limit",
                        Some(children[index].len() - 32),
                    );
                }
            }
            if entry.card["tool_kind"] == "subagent"
                && (entry.task_total.is_some() || !task_children.is_empty())
            {
                entry.card["blocks"]
                    .as_array_mut()
                    .unwrap()
                    .retain(|block| block["type"] != "progress");
                if entry.card["blocks"].as_array().unwrap().len() < 16 {
                    let total = entry.task_total.filter(|total| tasks_finished <= *total);
                    entry.card["blocks"].as_array_mut().unwrap().push(json!({"type":"progress","label":"Tasks finished","completed":tasks_finished,"total":total,"unit":"items"}));
                } else {
                    tool_cards::omit(&mut entry.card, "progress", "size_limit", None);
                }
            }
            entry.card["omissions"]
                .as_array_mut()
                .unwrap()
                .retain(|omission| omission["subject"] != "ancestry");
            if let Some(reason) = ancestry_reasons[index] {
                tool_cards::omit(&mut entry.card, "ancestry", reason, None);
            }
            tool_cards::bound_card(&mut entry.card);
            if self.retained_bytes - previous + tool_cards::bytes(&entry.card) > RETAINED_BYTES {
                tool_cards::make_core(&mut entry.card, "budget_limit");
            }
            self.retained_bytes = self.retained_bytes - previous + tool_cards::bytes(&entry.card);
        }
        related
    }
    fn emit_related(
        &mut self,
        events: &Events,
        changed: usize,
        related: Vec<usize>,
    ) -> anyhow::Result<()> {
        // Hierarchy changes can resolve earlier children. Equal snapshots emit nothing.
        for index in related {
            if index != changed {
                self.emit(events, index, false)?;
            }
        }
        Ok(())
    }
    fn emit(&mut self, events: &Events, index: usize, authoritative: bool) -> anyhow::Result<()> {
        let entry = &mut self.entries[index];
        if entry.awaiting_detail {
            return Ok(());
        }
        let previous = tool_cards::bytes(&entry.card);
        let reserved = entry.last.is_none() || (entry.finished && !entry.terminal_sent);
        let mut candidate = entry.card.clone();
        if entry.last.is_some() {
            candidate["revision"] = json!(candidate["revision"].as_u64().unwrap() + 1);
        }
        tool_cards::bound_card(&mut candidate);
        let cost = |size: usize| {
            if reserved {
                size.saturating_sub(CORE_BYTES)
            } else {
                size
            }
        };
        if self.retained_bytes - previous + tool_cards::bytes(&candidate) > RETAINED_BYTES
            || self.optional_bytes + cost(tool_cards::bytes(&candidate)) > OPTIONAL_BYTES
            || (!reserved && self.optional_snapshots == OPTIONAL_SNAPSHOTS)
        {
            tool_cards::make_core(&mut candidate, "budget_limit");
            tool_cards::omit(&mut candidate, "updates", "budget_limit", None);
        }
        // Hash excludes revision: suppressed updates assign no revision and retain no log.
        let signature = snapshot_hash(&candidate);
        if entry.last == Some(signature) {
            return Ok(());
        }
        let size = tool_cards::bytes(&candidate);
        if !reserved
            && (self.optional_bytes + cost(size) > OPTIONAL_BYTES
                || self.optional_snapshots == OPTIONAL_SNAPSHOTS)
        {
            if authoritative {
                return Err(RunFailure("content_limit").into());
            }
            candidate["revision"] = entry.card["revision"].clone();
            self.retained_bytes = self.retained_bytes - previous + tool_cards::bytes(&candidate);
            entry.card = candidate;
            return Ok(());
        }
        let mut core = candidate.clone();
        tool_cards::make_core(&mut core, "size_limit");
        if size > tool_cards::CARD_BYTES
            || tool_cards::bytes(&core) > CORE_BYTES
            || self.optional_bytes + cost(size) > OPTIONAL_BYTES
            || self.retained_bytes - previous + size > RETAINED_BYTES
        {
            return Err(RunFailure("content_limit").into());
        }
        events.emit(
            "tool.card",
            json!({"activity_id":entry.id,"part":0,"last_part":true,"card":candidate}),
            true,
        )?;
        self.retained_bytes = self.retained_bytes - previous + size;
        entry.card = candidate;
        entry.last = Some(signature);
        entry.terminal_sent |= entry.finished;
        self.optional_bytes += cost(size);
        if !reserved {
            self.optional_snapshots += 1;
        }
        Ok(())
    }
    pub(super) fn finish(&mut self, events: &Events) -> anyhow::Result<()> {
        self.closed = true;
        for index in 0..self.entries.len() {
            self.entries[index].awaiting_detail = false;
            if !self.entries[index].finished {
                let previous = tool_cards::bytes(&self.entries[index].card);
                self.entries[index].finished = true;
                self.entries[index].card["state"] = json!("finished");
                self.entries[index].card["outcome"] = json!(
                    self.entries[index]
                        .result_outcome
                        .as_deref()
                        .unwrap_or("unknown")
                );
                if let Some(mut task) = self.entries[index].task_telemetry.take() {
                    task.outcome = self.entries[index].card["outcome"]
                        .as_str()
                        .map(str::to_owned);
                    tool_cards::project_task_telemetry(
                        &mut self.entries[index].card,
                        &task,
                        "not_confirmed",
                    );
                }
                self.retained_bytes =
                    self.retained_bytes - previous + tool_cards::bytes(&self.entries[index].card);
                // Run completion/requested cancellation does not prove tool completion or rollback.
            }
        }
        self.refresh_hierarchy(None);
        for index in 0..self.entries.len() {
            self.emit(events, index, true)?;
        }
        Ok(())
    }
}

fn snapshot_hash(card: &Value) -> [u8; 32] {
    let mut normalized = card.clone();
    normalized["revision"] = json!(0);
    Sha256::digest(serde_json::to_vec(&normalized).expect("wire card")).into()
}
