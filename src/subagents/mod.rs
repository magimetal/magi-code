pub(crate) mod profiles;

use crate::{
    agent::{AgentOutputSink, AgentRunRequest, AgentSession},
    cancellation::AgentCancellation,
    output::{
        ActivityEvent, ActivityId, ActivityKind, ActivityMetadata, ActivitySender, ActivityStatus,
        OutputEvent, ToolStatus,
    },
    providers::Provider,
    sessions::SessionManager,
    tool_display::format_tool_activity_detail_block,
    tools::{
        ToolResult, ToolResultDisplay, ToolRuntime,
        contract::{metadata_key as meta, tool_name},
    },
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    thread,
};

pub const MAX_SUBAGENT_TASKS: usize = 10;
pub const DEFAULT_SUBAGENT_CONCURRENCY: usize = 4;
pub const MAX_SUBAGENT_CONCURRENCY: usize = 4;
pub const MAX_SUBAGENT_DEPTH: usize = 1;

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct SubagentTask {
    pub intent: String,
    pub agent: Option<String>,
    pub identity: Option<String>,
    pub context: Option<String>,
    pub cwd: Option<PathBuf>,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ParallelSubagentsArgs {
    pub tasks: Vec<SubagentTask>,
    pub concurrency: Option<usize>,
}

impl ParallelSubagentsArgs {
    pub(crate) fn from_validated_parts(
        tasks: Vec<SubagentTask>,
        concurrency: Option<usize>,
    ) -> anyhow::Result<Self> {
        let args = Self { tasks, concurrency };
        args.validated_concurrency()?;
        Ok(args)
    }

    pub(crate) fn validated_concurrency(&self) -> anyhow::Result<usize> {
        if self.tasks.is_empty() {
            anyhow::bail!("parallel_subagents requires at least one task");
        }
        if self.tasks.len() > MAX_SUBAGENT_TASKS {
            anyhow::bail!(
                "parallel_subagents supports at most {MAX_SUBAGENT_TASKS} tasks per batch"
            );
        }
        for (index, task) in self.tasks.iter().enumerate() {
            if task.intent.trim().is_empty() {
                anyhow::bail!("task {index} intent must not be empty");
            }
            if let Some(identity) = &task.identity {
                profiles::validate_subagent_identity_id(identity).map_err(|error| {
                    anyhow::anyhow!("task {index} identity is invalid: {error}")
                })?;
            }
        }
        let concurrency = self.concurrency.unwrap_or(DEFAULT_SUBAGENT_CONCURRENCY);
        if !(1..=MAX_SUBAGENT_CONCURRENCY).contains(&concurrency) {
            anyhow::bail!("concurrency must be between 1 and {MAX_SUBAGENT_CONCURRENCY}");
        }
        Ok(concurrency)
    }
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct SubagentTaskResult {
    pub id: String,
    pub status: SubagentStatus,
    pub intent: String,
    pub agent: Option<String>,
    pub identity: Option<String>,
    pub cwd: PathBuf,
    pub session_id: Option<String>,
    pub session_path: Option<PathBuf>,
    pub changed_files: Vec<PathBuf>,
    pub output: String,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum SubagentStatus {
    Completed,
    Failed,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ParallelSubagentsSummary {
    pub total: usize,
    pub completed: usize,
    pub failed: usize,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ParallelSubagentsOutput {
    pub summary: ParallelSubagentsSummary,
    pub results: Vec<SubagentTaskResult>,
}

#[derive(Clone)]
pub struct SubagentRunConfig {
    pub parent_agent: AgentSession,
    pub provider: Arc<dyn Provider>,
    pub parent_tools: ToolRuntime,
    pub parent_cwd: PathBuf,
    pub cancellation: AgentCancellation,
    pub profiles: BTreeMap<String, profiles::SubagentProfile>,
    pub sessions_root: Option<PathBuf>,
    pub depth: usize,
    pub parent_activity_id: Option<ActivityId>,
    pub activity_sender: Option<ActivitySender>,
}

pub fn dispatch_parallel_subagents(arguments: Value, config: SubagentRunConfig) -> ToolResult {
    match serde_json::from_value::<ParallelSubagentsArgs>(arguments)
        .map_err(anyhow::Error::from)
        .and_then(|args| run_parallel_subagents(args, config))
    {
        Ok(output) => ToolResult {
            tool_name: tool_name::PARALLEL_SUBAGENTS.to_string(),
            success: output.summary.failed == 0,
            content: serde_json::to_string_pretty(&output).unwrap_or_else(|_| "{}".to_string()),
            metadata: json!({(meta::SUMMARY): output.summary}),
            display: ToolResultDisplay::default(),
        },
        Err(error) => ToolResult {
            tool_name: tool_name::PARALLEL_SUBAGENTS.to_string(),
            success: false,
            content: error.to_string(),
            metadata: json!({}),
            display: ToolResultDisplay::default(),
        },
    }
}

pub fn run_parallel_subagents(
    args: ParallelSubagentsArgs,
    config: SubagentRunConfig,
) -> anyhow::Result<ParallelSubagentsOutput> {
    if config.depth >= MAX_SUBAGENT_DEPTH {
        anyhow::bail!("parallel_subagents nesting limit reached");
    }
    config.cancellation.check()?;
    let concurrency = args.validated_concurrency()?.min(args.tasks.len());

    let synthetic_batch = config.parent_activity_id.is_none();
    let batch_id = config
        .parent_activity_id
        .clone()
        .unwrap_or_else(|| ActivityId::new("subagents"));
    if synthetic_batch {
        emit_activity(
            &config,
            ActivityEvent::Started {
                id: batch_id.clone(),
                parent_id: None,
                kind: ActivityKind::SubagentBatch,
                status: ActivityStatus::Running,
                metadata: ActivityMetadata::new(format!(
                    "parallel_subagents · {} tasks",
                    args.tasks.len()
                )),
            },
        );
    }
    let result =
        SubagentScheduler::new(args.tasks, concurrency, config.clone(), batch_id.clone())?.run();
    if synthetic_batch {
        emit_activity(
            &config,
            ActivityEvent::Finished {
                id: batch_id,
                status: match &result {
                    Ok(output) if output.summary.failed == 0 => ActivityStatus::Success,
                    Ok(_) => ActivityStatus::Failed,
                    Err(_) => ActivityStatus::Failed,
                },
                metadata: None,
            },
        );
    }
    result
}

#[derive(Debug)]
struct PreparedSubagentTask {
    index: usize,
    id: String,
    task: SubagentTask,
    cwd: PathBuf,
}

type SharedTaskQueue = Arc<Mutex<std::vec::IntoIter<PreparedSubagentTask>>>;
type SharedTaskResults = Arc<Mutex<Vec<Option<SubagentTaskResult>>>>;

struct SubagentScheduler {
    queue: SharedTaskQueue,
    results: SharedTaskResults,
    concurrency: usize,
    config: SubagentRunConfig,
    batch_id: ActivityId,
}

impl SubagentScheduler {
    fn new(
        tasks: Vec<SubagentTask>,
        concurrency: usize,
        config: SubagentRunConfig,
        batch_id: ActivityId,
    ) -> anyhow::Result<Self> {
        let prepared = tasks
            .into_iter()
            .enumerate()
            .map(|(index, task)| {
                let cwd = resolve_child_cwd(
                    &config.parent_cwd,
                    task.cwd.as_deref(),
                    config.parent_tools.parallel_subagents_absolute_paths(),
                )?;
                Ok(PreparedSubagentTask {
                    index,
                    id: format!("g{}", index + 1),
                    task,
                    cwd,
                })
            })
            .collect::<anyhow::Result<Vec<_>>>()?;

        Ok(Self {
            concurrency,
            results: Arc::new(Mutex::new(vec![None; prepared.len()])),
            queue: Arc::new(Mutex::new(prepared.into_iter())),
            config,
            batch_id,
        })
    }

    fn run(self) -> anyhow::Result<ParallelSubagentsOutput> {
        let mut workers = Vec::new();

        for _ in 0..self.concurrency {
            workers.push(Self::spawn_worker(
                Arc::clone(&self.queue),
                Arc::clone(&self.results),
                self.config.clone(),
                self.batch_id.clone(),
            ));
        }

        let mut worker_error = None;
        for worker in workers {
            let result = match worker.join() {
                Ok(result) => result,
                Err(_) => Err(anyhow::anyhow!("subagent worker panicked")),
            };
            if let Err(error) = result
                && worker_error.is_none()
            {
                worker_error = Some(error);
            }
        }
        self.config.cancellation.check()?;
        if let Some(error) = worker_error {
            return Err(error);
        }

        let results = Self::finish_results(self.results)?;
        Ok(output_from_results(results))
    }

    fn spawn_worker(
        queue: SharedTaskQueue,
        results: SharedTaskResults,
        config: SubagentRunConfig,
        batch_id: ActivityId,
    ) -> thread::JoinHandle<anyhow::Result<()>> {
        thread::spawn(move || Self::run_worker(queue, results, config, batch_id))
    }

    fn run_worker(
        queue: SharedTaskQueue,
        results: SharedTaskResults,
        config: SubagentRunConfig,
        batch_id: ActivityId,
    ) -> anyhow::Result<()> {
        loop {
            config.cancellation.check()?;
            let Some(prepared) = Self::next_task(&queue)? else {
                break;
            };
            let result =
                run_one_subagent(prepared.id, prepared.task, prepared.cwd, &config, &batch_id);
            Self::record_result(&results, prepared.index, result)?;
            config.cancellation.check()?;
        }
        Ok(())
    }

    fn next_task(queue: &SharedTaskQueue) -> anyhow::Result<Option<PreparedSubagentTask>> {
        queue
            .lock()
            .map_err(|_| anyhow::anyhow!("subagent queue mutex poisoned"))
            .map(|mut queue| queue.next())
    }

    fn record_result(
        results: &SharedTaskResults,
        index: usize,
        result: SubagentTaskResult,
    ) -> anyhow::Result<()> {
        let mut results = results
            .lock()
            .map_err(|_| anyhow::anyhow!("subagent results mutex poisoned"))?;
        let slot = results
            .get_mut(index)
            .ok_or_else(|| anyhow::anyhow!("subagent result index out of bounds: {index}"))?;
        *slot = Some(result);
        Ok(())
    }

    fn finish_results(results: SharedTaskResults) -> anyhow::Result<Vec<SubagentTaskResult>> {
        Arc::try_unwrap(results)
            .map_err(|_| anyhow::anyhow!("subagent results still shared"))?
            .into_inner()
            .map_err(|_| anyhow::anyhow!("subagent results mutex poisoned"))?
            .into_iter()
            .enumerate()
            .map(|(index, result)| {
                result.ok_or_else(|| anyhow::anyhow!("subagent result missing at index {index}"))
            })
            .collect()
    }
}

fn output_from_results(results: Vec<SubagentTaskResult>) -> ParallelSubagentsOutput {
    let completed = results
        .iter()
        .filter(|result| result.status == SubagentStatus::Completed)
        .count();
    let failed = results
        .iter()
        .filter(|result| result.status == SubagentStatus::Failed)
        .count();
    ParallelSubagentsOutput {
        summary: ParallelSubagentsSummary {
            total: results.len(),
            completed,
            failed,
        },
        results,
    }
}

fn run_one_subagent(
    id: String,
    task: SubagentTask,
    cwd: PathBuf,
    config: &SubagentRunConfig,
    batch_id: &ActivityId,
) -> SubagentTaskResult {
    let task_activity_id = ActivityId::new(format!("{}/{}", batch_id.as_str(), id));
    emit_activity(
        config,
        ActivityEvent::Started {
            id: task_activity_id.clone(),
            parent_id: Some(batch_id.clone()),
            kind: ActivityKind::SubagentTask,
            status: ActivityStatus::Running,
            metadata: subagent_task_activity_metadata(&id, &task),
        },
    );
    let child_agent = match child_agent_for_task(&task, config) {
        Ok(agent) => agent,
        Err(error) => {
            return finish_failed_subagent(
                config,
                task_activity_id,
                id,
                task,
                cwd,
                error.to_string(),
            );
        }
    };
    let session = match config.sessions_root.as_ref() {
        Some(root) => match SessionManager::new(root.join("subagents")).create() {
            Ok(session) => Some(session),
            Err(error) => {
                return finish_failed_subagent(
                    config,
                    task_activity_id,
                    id,
                    task,
                    cwd,
                    format!("subagent session creation failed: {error}"),
                );
            }
        },
        None => None,
    };
    let prompt = subagent_prompt(&id, &task);
    let mut tools = match config
        .parent_tools
        .clone_for_cwd_with_subagent_depth(&cwd, config.depth + 1)
    {
        Ok(tools) => tools,
        Err(error) => {
            return finish_failed_subagent(
                config,
                task_activity_id,
                id,
                task,
                cwd,
                error.to_string(),
            );
        }
    };
    let child_config = SubagentRunConfig {
        parent_agent: config.parent_agent.clone(),
        provider: Arc::clone(&config.provider),
        parent_tools: tools.clone(),
        parent_cwd: cwd.clone(),
        cancellation: config.cancellation.clone(),
        profiles: config.profiles.clone(),
        sessions_root: config.sessions_root.clone(),
        depth: config.depth + 1,
        parent_activity_id: Some(task_activity_id.clone()),
        activity_sender: config.activity_sender.clone(),
    };
    tools = tools.with_parallel_subagents(move |arguments, context| {
        let mut config = child_config.clone();
        config.parent_activity_id = context.parent_activity_id;
        config.activity_sender = context.activity_sender;
        dispatch_parallel_subagents(arguments, config)
    });
    let mut child_sink = SubagentActivitySink {
        parent_id: task_activity_id.clone(),
        activity_sender: config.activity_sender.clone(),
        assistant_id: ActivityId::new(format!("{}/assistant", task_activity_id.as_str())),
        assistant_started: false,
    };
    let run_result = child_agent.run_print_with_tools_streaming_output_cancellable(
        config.provider.as_ref(),
        AgentRunRequest {
            prompt: &prompt,
            tools: Some(&tools),
            hooks: None,
            session: session.as_ref(),
            cwd: &cwd,
            output_sink: Some(&mut child_sink),
            cancellation: config.cancellation.clone(),
            session_title_job: None,
        },
    );
    match run_result {
        Ok(output) => {
            child_sink.finish_assistant(ActivityStatus::Success);
            emit_activity(
                config,
                ActivityEvent::Finished {
                    id: task_activity_id,
                    status: ActivityStatus::Success,
                    metadata: None,
                },
            );
            SubagentTaskResult {
                id,
                status: SubagentStatus::Completed,
                intent: task.intent,
                agent: task.agent,
                identity: task.identity,
                cwd,
                session_id: session.as_ref().map(|session| session.id().to_string()),
                session_path: session.as_ref().map(|session| session.path().to_path_buf()),
                changed_files: changed_files_from_tool_results(&output.tool_results),
                output: output.text,
                error: None,
            }
        }
        Err(error) => {
            child_sink.finish_assistant(ActivityStatus::Failed);
            finish_failed_subagent(config, task_activity_id, id, task, cwd, error.to_string())
        }
    }
}

fn subagent_task_activity_metadata(id: &str, task: &SubagentTask) -> ActivityMetadata {
    let mut metadata = ActivityMetadata::new(format!("{} · {}", id, task.intent));
    if let Some(identity) = &task.identity {
        metadata
            .fields
            .push(("identity".to_string(), identity.clone()));
    }
    if let Some(agent) = &task.agent {
        metadata.fields.push(("agent".to_string(), agent.clone()));
    }
    metadata
}

fn child_agent_for_task(
    task: &SubagentTask,
    config: &SubagentRunConfig,
) -> anyhow::Result<AgentSession> {
    let Some(identity) = task.identity.as_deref() else {
        return Ok(config.parent_agent.clone());
    };
    let identity = profiles::validate_subagent_identity_id(identity)?;
    let profile = config.profiles.get(&identity).ok_or_else(|| {
        anyhow::anyhow!(
            "subagent identity '{identity}' is unavailable: no matching profile found under $MC_HOME/subagents"
        )
    })?;
    Ok(config
        .parent_agent
        .with_appended_system_prompt(&profile.prompt))
}

fn emit_activity(config: &SubagentRunConfig, event: ActivityEvent) {
    if let Some(sender) = &config.activity_sender {
        sender(event);
    }
}

struct SubagentActivitySink {
    parent_id: ActivityId,
    activity_sender: Option<ActivitySender>,
    assistant_id: ActivityId,
    assistant_started: bool,
}

impl SubagentActivitySink {
    fn finish_assistant(&mut self, status: ActivityStatus) {
        if self.assistant_started {
            let _ = self.activity_event(ActivityEvent::Finished {
                id: self.assistant_id.clone(),
                status,
                metadata: None,
            });
        }
    }
}

impl AgentOutputSink for SubagentActivitySink {
    fn assistant_delta(&mut self, text: &str) -> anyhow::Result<()> {
        if !self.assistant_started {
            self.assistant_started = true;
            self.activity_event(ActivityEvent::Started {
                id: self.assistant_id.clone(),
                parent_id: Some(self.parent_id.clone()),
                kind: ActivityKind::Assistant,
                status: ActivityStatus::Running,
                metadata: ActivityMetadata::new("assistant"),
            })?;
        }
        self.activity_event(ActivityEvent::Delta {
            id: self.assistant_id.clone(),
            preview: text.to_string(),
        })
    }

    fn output_event(&mut self, event: OutputEvent) -> anyhow::Result<()> {
        match event {
            OutputEvent::ToolStarted { .. } => Ok(()),
            OutputEvent::ToolResult {
                call,
                result,
                summary,
            } => {
                let preview = format_tool_activity_detail_block(&call, &result);
                let status = match summary.status {
                    ToolStatus::Running => ActivityStatus::Running,
                    ToolStatus::Success => ActivityStatus::Success,
                    ToolStatus::Failure => ActivityStatus::Failed,
                };
                self.activity_event(ActivityEvent::FinalPreview {
                    id: ActivityId::new(call.id.clone()),
                    preview,
                    metadata: Some(ActivityMetadata {
                        label: summary.label.clone(),
                        detail: Some(final_preview_detail(&summary.tool_name)),
                        fields: summary.metadata.clone(),
                    }),
                    status: Some(status),
                })
            }
            OutputEvent::AssistantDelta { text } => self.assistant_delta(&text),
            OutputEvent::SessionHeader { .. }
            | OutputEvent::UserPrompt { .. }
            | OutputEvent::ContextUsage { .. }
            | OutputEvent::Diagnostic { .. }
            | OutputEvent::HookDiagnostic { .. }
            | OutputEvent::AssistantComplete { .. } => Ok(()),
        }
    }

    fn activity_event(&mut self, event: ActivityEvent) -> anyhow::Result<()> {
        if let Some(sender) = &self.activity_sender {
            sender(event);
        }
        Ok(())
    }

    fn activity_sender(&self) -> Option<ActivitySender> {
        self.activity_sender.clone()
    }

    fn current_parent_activity_id(&self) -> Option<ActivityId> {
        Some(self.parent_id.clone())
    }

    fn tool_block(&mut self, _block: &str) -> anyhow::Result<()> {
        Ok(())
    }
}

fn final_preview_detail(tool_name: &str) -> String {
    match tool_name {
        "bash" | "shell" => "bash preview: final output only".to_string(),
        _ => "final tool output preview".to_string(),
    }
}

fn subagent_prompt(id: &str, task: &SubagentTask) -> String {
    let mut prompt = format!("Subagent {id} task intent:\n{}\n", task.intent);
    if let Some(agent) = &task.agent {
        prompt.push_str(&format!("\nAgent label/persona: {agent}\n"));
    }
    if let Some(context) = &task.context {
        prompt.push_str("\nTask context:\n");
        prompt.push_str(context);
        prompt.push('\n');
    }
    prompt
}

fn finish_failed_subagent(
    config: &SubagentRunConfig,
    task_activity_id: ActivityId,
    id: String,
    task: SubagentTask,
    cwd: PathBuf,
    error: String,
) -> SubagentTaskResult {
    let result = failed_result(id, task, cwd, error);
    emit_activity(
        config,
        ActivityEvent::Finished {
            id: task_activity_id,
            status: ActivityStatus::Failed,
            metadata: None,
        },
    );
    result
}

fn failed_result(
    id: String,
    task: SubagentTask,
    cwd: PathBuf,
    error: String,
) -> SubagentTaskResult {
    SubagentTaskResult {
        id,
        status: SubagentStatus::Failed,
        intent: task.intent,
        agent: task.agent,
        identity: task.identity,
        cwd,
        session_id: None,
        session_path: None,
        changed_files: Vec::new(),
        output: String::new(),
        error: Some(error),
    }
}

fn changed_files_from_tool_results(tool_results: &[ToolResult]) -> Vec<PathBuf> {
    tool_results
        .iter()
        .filter(|result| result.success && matches!(result.tool_name.as_str(), "write" | "edit"))
        .filter_map(|result| result.metadata.get("path").and_then(Value::as_str))
        .map(PathBuf::from)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

fn resolve_child_cwd(
    parent_cwd: &Path,
    child_cwd: Option<&Path>,
    allow_absolute_paths: bool,
) -> anyhow::Result<PathBuf> {
    let parent_canonical = parent_cwd.canonicalize()?;
    if !parent_canonical.is_dir() {
        anyhow::bail!(
            "parent cwd is not a directory: {}",
            parent_canonical.display()
        );
    }
    let child_is_absolute = child_cwd.is_some_and(Path::is_absolute);
    let cwd = match child_cwd {
        Some(path) if path.is_absolute() => path.to_path_buf(),
        Some(path) => parent_canonical.join(path),
        None => parent_canonical.clone(),
    };
    let canonical = cwd.canonicalize()?;
    if !canonical.is_dir() {
        anyhow::bail!("subagent cwd is not a directory: {}", canonical.display());
    }
    if (!child_is_absolute || !allow_absolute_paths) && !canonical.starts_with(&parent_canonical) {
        anyhow::bail!(
            "subagent cwd '{}' escapes parent cwd '{}' (tools.parallel_subagents.absolute_paths is false)",
            canonical.display(),
            parent_canonical.display()
        );
    }
    Ok(canonical)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        instructions::{InstructionFile, InstructionSourceKind},
        providers::{ProviderEvent, ProviderRequest, ToolCall},
        skills::{Skill, SkillDiscovery, filter_enabled_skills},
    };
    use serde_json::json;
    use std::{
        collections::{BTreeMap, BTreeSet},
        sync::atomic::{AtomicBool, AtomicUsize, Ordering},
        time::Duration,
    };

    #[test]
    fn subagent_activity_sink_tool_result_final_preview() {
        let events = Arc::new(Mutex::new(Vec::new()));
        let captured = events.clone();
        let sender: ActivitySender = Arc::new(move |event| {
            captured.lock().unwrap().push(event);
        });
        let mut sink = SubagentActivitySink {
            parent_id: ActivityId::new("task-g1"),
            activity_sender: Some(sender),
            assistant_id: ActivityId::new("task-g1/assistant"),
            assistant_started: false,
        };
        let call = ToolCall {
            id: "child_tool".to_string(),
            name: "bash".to_string(),
            arguments: json!({"command":"false","timeout":5}),
        };
        let result = ToolResult {
            tool_name: "bash".to_string(),
            success: false,
            content: "stderr: boom".to_string(),
            metadata: json!({"exit_code":1}),
            display: crate::tools::ToolResultDisplay::default(),
        };
        let summary = crate::output::tool_display_summary(&call, &result);

        sink.output_event(OutputEvent::ToolResult {
            call: Box::new(call),
            result: Box::new(result),
            summary: Box::new(summary),
        })
        .unwrap();

        let events = events.lock().unwrap();
        assert_eq!(events.len(), 1);
        assert!(matches!(
            &events[0],
            ActivityEvent::FinalPreview {
                id,
                preview,
                status: Some(ActivityStatus::Failed),
                ..
            } if id.as_str() == "child_tool"
                && preview.contains("--- TOOL START: bash ---")
                && preview.contains("STATUS: failure")
                && preview.contains("OUTPUT:\nstderr: boom")
        ));
        assert!(!matches!(events[0], ActivityEvent::Delta { .. }));
    }

    #[test]
    fn subagent_activity_sink_edit_tool_result_final_preview_includes_diff() {
        let events = Arc::new(Mutex::new(Vec::new()));
        let captured = events.clone();
        let sender: ActivitySender = Arc::new(move |event| {
            captured.lock().unwrap().push(event);
        });
        let mut sink = SubagentActivitySink {
            parent_id: ActivityId::new("task-g1"),
            activity_sender: Some(sender),
            assistant_id: ActivityId::new("task-g1/assistant"),
            assistant_started: false,
        };
        let call = ToolCall {
            id: "child_edit".to_string(),
            name: "edit".to_string(),
            arguments: json!({
                "path":"src/lib.rs",
                "edits":[{"oldText":"old line\n","newText":"new line\n"}]
            }),
        };
        let result = ToolResult {
            tool_name: "edit".to_string(),
            success: true,
            content: "applied 1 edits".to_string(),
            metadata: json!({"path":"src/lib.rs","edits":1}),
            display: crate::tools::ToolResultDisplay {
                edit_diff: Some(
                    "diff --git a/src/lib.rs b/src/lib.rs\n--- a/src/lib.rs\n+++ b/src/lib.rs\n@@ -1 +1 @@\n-old line\n+new line\n"
                        .to_string(),
                ),
            },
        };
        let summary = crate::output::tool_display_summary(&call, &result);

        sink.output_event(OutputEvent::ToolResult {
            call: Box::new(call),
            result: Box::new(result),
            summary: Box::new(summary),
        })
        .unwrap();

        let events = events.lock().unwrap();
        assert_eq!(events.len(), 1);
        assert!(matches!(
            &events[0],
            ActivityEvent::FinalPreview {
                id,
                preview,
                status: Some(ActivityStatus::Success),
                ..
            } if id.as_str() == "child_edit"
                && preview.contains("--- TOOL START: edit ---")
                && preview.contains("STATUS: success")
                && preview.contains("OUTPUT:\napplied 1 edits")
                && preview.contains("DIFF:\ndiff --git a/src/lib.rs b/src/lib.rs")
                && preview.contains("-old line")
                && preview.contains("+new line")
        ));
    }

    struct CountingProvider {
        active: AtomicUsize,
        max_active: AtomicUsize,
        fail_on: String,
        requests: Mutex<Vec<ProviderRequest>>,
    }

    impl CountingProvider {
        fn new(fail_on: &str) -> Self {
            Self {
                active: AtomicUsize::new(0),
                max_active: AtomicUsize::new(0),
                fail_on: fail_on.to_string(),
                requests: Mutex::new(Vec::new()),
            }
        }
    }

    impl Provider for CountingProvider {
        fn stream(
            &self,
            request: ProviderRequest,
            on_event: &mut dyn FnMut(ProviderEvent) -> anyhow::Result<()>,
        ) -> anyhow::Result<()> {
            self.requests.lock().unwrap().push(request.clone());
            let now = self.active.fetch_add(1, Ordering::SeqCst) + 1;
            self.max_active.fetch_max(now, Ordering::SeqCst);
            thread::sleep(Duration::from_millis(20));
            self.active.fetch_sub(1, Ordering::SeqCst);
            let messages = request.messages();
            let user = messages
                .last()
                .map(|m| m.content.as_str())
                .unwrap_or_default();
            if user.contains(&self.fail_on) {
                anyhow::bail!("planned failure");
            }
            on_event(ProviderEvent::TextDelta(
                user.lines().next().unwrap_or_default().to_string(),
            ))?;
            on_event(ProviderEvent::Done)?;
            Ok(())
        }
    }

    fn config(provider: Arc<dyn Provider>, cwd: &Path) -> SubagentRunConfig {
        SubagentRunConfig {
            parent_agent: AgentSession::new(
                "model",
                &[],
                &crate::skills::SkillDiscovery::default(),
            ),
            provider,
            parent_tools: ToolRuntime::new(cwd).unwrap(),
            parent_cwd: cwd.to_path_buf(),
            cancellation: AgentCancellation::default(),
            profiles: BTreeMap::new(),
            sessions_root: None,
            depth: 0,
            parent_activity_id: None,
            activity_sender: None,
        }
    }

    struct WritingProvider {
        requests: Mutex<Vec<ProviderRequest>>,
    }

    impl WritingProvider {
        fn new() -> Self {
            Self {
                requests: Mutex::new(Vec::new()),
            }
        }
    }

    impl Provider for WritingProvider {
        fn stream(
            &self,
            request: ProviderRequest,
            on_event: &mut dyn FnMut(ProviderEvent) -> anyhow::Result<()>,
        ) -> anyhow::Result<()> {
            let has_tool_result = !request.tool_results().is_empty();
            self.requests.lock().unwrap().push(request);
            if has_tool_result {
                on_event(ProviderEvent::TextDelta("done".to_string()))?;
            } else {
                on_event(ProviderEvent::ToolCall(ToolCall {
                    id: "write_1".to_string(),
                    name: "write".to_string(),
                    arguments: json!({"path":"child.txt","content":"made by child"}),
                }))?;
            }
            on_event(ProviderEvent::Done)?;
            Ok(())
        }
    }

    fn profile(id: &str, prompt: &str) -> profiles::SubagentProfile {
        profiles::SubagentProfile {
            id: id.to_string(),
            name: id.to_string(),
            description: format!("{id} description"),
            path: PathBuf::from(format!("{id}.md")),
            prompt: prompt.to_string(),
        }
    }

    struct NestedSubagentsProvider {
        requests: Mutex<Vec<ProviderRequest>>,
    }

    struct ChildCancelingProvider {
        cancel: Arc<AtomicBool>,
        requests: Mutex<Vec<ProviderRequest>>,
    }

    impl ChildCancelingProvider {
        fn new(cancel: Arc<AtomicBool>) -> Self {
            Self {
                cancel,
                requests: Mutex::new(Vec::new()),
            }
        }
    }

    impl Provider for ChildCancelingProvider {
        fn stream(
            &self,
            request: ProviderRequest,
            on_event: &mut dyn FnMut(ProviderEvent) -> anyhow::Result<()>,
        ) -> anyhow::Result<()> {
            self.requests.lock().unwrap().push(request);
            on_event(ProviderEvent::TextDelta("before cancel".to_string()))?;
            self.cancel.store(true, Ordering::SeqCst);
            on_event(ProviderEvent::TextDelta("after cancel".to_string()))?;
            on_event(ProviderEvent::Done)?;
            Ok(())
        }
    }

    impl NestedSubagentsProvider {
        fn new() -> Self {
            Self {
                requests: Mutex::new(Vec::new()),
            }
        }
    }

    impl Provider for NestedSubagentsProvider {
        fn stream(
            &self,
            request: ProviderRequest,
            on_event: &mut dyn FnMut(ProviderEvent) -> anyhow::Result<()>,
        ) -> anyhow::Result<()> {
            let has_tool_result = !request.tool_results().is_empty();
            self.requests.lock().unwrap().push(request);
            if has_tool_result {
                on_event(ProviderEvent::TextDelta("nested rejected".to_string()))?;
            } else {
                on_event(ProviderEvent::ToolCall(ToolCall {
                    id: "nested_1".to_string(),
                    name: "parallel_subagents".to_string(),
                    arguments: json!({"tasks":[{"intent":"nested"}],"concurrency":1}),
                }))?;
            }
            on_event(ProviderEvent::Done)?;
            Ok(())
        }
    }

    #[test]
    fn scheduler_preserves_order_and_isolates_failures() {
        let temp = tempfile::TempDir::new().unwrap();
        let provider = Arc::new(CountingProvider::new("fail"));
        let output = run_parallel_subagents(
            ParallelSubagentsArgs {
                concurrency: Some(2),
                tasks: vec![
                    SubagentTask {
                        intent: "first".into(),
                        agent: Some("a".into()),
                        identity: None,
                        context: None,
                        cwd: None,
                    },
                    SubagentTask {
                        intent: "fail this".into(),
                        agent: None,
                        identity: None,
                        context: None,
                        cwd: None,
                    },
                    SubagentTask {
                        intent: "third".into(),
                        agent: None,
                        identity: None,
                        context: None,
                        cwd: None,
                    },
                ],
            },
            config(provider.clone(), temp.path()),
        )
        .unwrap();

        assert_eq!(output.summary.total, 3);
        assert_eq!(output.summary.completed, 2);
        assert_eq!(output.summary.failed, 1);
        assert_eq!(output.results[0].id, "g1");
        assert_eq!(output.results[1].id, "g2");
        assert_eq!(output.results[2].id, "g3");
        assert_eq!(output.results[1].status, SubagentStatus::Failed);
        assert!(provider.max_active.load(Ordering::SeqCst) <= 2);
    }

    #[test]
    fn parent_cancellation_reaches_child_agent_run() {
        let temp = tempfile::TempDir::new().unwrap();
        let cancel = Arc::new(AtomicBool::new(false));
        let provider = Arc::new(ChildCancelingProvider::new(Arc::clone(&cancel)));
        let mut cfg = config(provider.clone(), temp.path());
        cfg.cancellation = AgentCancellation::new(cancel);

        let error = run_parallel_subagents(
            ParallelSubagentsArgs {
                concurrency: Some(1),
                tasks: vec![SubagentTask {
                    intent: "cancel child".into(),
                    agent: None,
                    identity: None,
                    context: None,
                    cwd: None,
                }],
            },
            cfg,
        )
        .unwrap_err();

        assert!(crate::cancellation::is_run_canceled(&error));
        assert_eq!(provider.requests.lock().unwrap().len(), 1);
    }

    #[test]
    fn scheduler_mutex_poisoning_returns_errors() {
        let task = PreparedSubagentTask {
            index: 0,
            id: "g1".to_string(),
            task: SubagentTask {
                intent: "one".to_string(),
                agent: None,
                identity: None,
                context: None,
                cwd: None,
            },
            cwd: PathBuf::from("."),
        };
        let queue: SharedTaskQueue = Arc::new(Mutex::new(vec![task].into_iter()));
        let poisoned_queue = Arc::clone(&queue);
        let _ = thread::spawn(move || {
            let _guard = poisoned_queue.lock().unwrap();
            panic!("poison queue");
        })
        .join();
        let queue_error = SubagentScheduler::next_task(&queue)
            .unwrap_err()
            .to_string();
        assert!(queue_error.contains("subagent queue mutex poisoned"));

        let results: SharedTaskResults = Arc::new(Mutex::new(vec![None]));
        let poisoned_results = Arc::clone(&results);
        let _ = thread::spawn(move || {
            let _guard = poisoned_results.lock().unwrap();
            panic!("poison results");
        })
        .join();
        let result_error = SubagentScheduler::record_result(
            &results,
            0,
            failed_result(
                "g1".to_string(),
                SubagentTask {
                    intent: "one".to_string(),
                    agent: None,
                    identity: None,
                    context: None,
                    cwd: None,
                },
                PathBuf::from("."),
                "failed".to_string(),
            ),
        )
        .unwrap_err()
        .to_string();
        assert!(result_error.contains("subagent results mutex poisoned"));
    }

    #[test]
    fn scheduler_missing_result_guard_returns_error() {
        let results: SharedTaskResults = Arc::new(Mutex::new(vec![None]));
        let error = SubagentScheduler::finish_results(results)
            .unwrap_err()
            .to_string();
        assert!(error.contains("subagent result missing at index 0"));
    }

    #[test]
    fn validates_min_one_and_max_ten_tasks() {
        let temp = tempfile::TempDir::new().unwrap();
        let provider = Arc::new(CountingProvider::new("never"));
        let empty_err = run_parallel_subagents(
            ParallelSubagentsArgs {
                concurrency: None,
                tasks: vec![],
            },
            config(provider.clone(), temp.path()),
        )
        .unwrap_err()
        .to_string();
        assert!(empty_err.contains("at least one task"));

        let err = run_parallel_subagents(
            ParallelSubagentsArgs {
                concurrency: None,
                tasks: (0..11)
                    .map(|i| SubagentTask {
                        intent: format!("t{i}"),
                        agent: None,
                        identity: None,
                        context: None,
                        cwd: None,
                    })
                    .collect(),
            },
            config(provider, temp.path()),
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("at most 10"));
    }

    #[test]
    fn child_prompt_reuses_parent_agents_filtered_skills_and_tools() {
        let temp = tempfile::TempDir::new().unwrap();
        let provider = Arc::new(CountingProvider::new("never"));
        let instructions = vec![InstructionFile {
            kind: InstructionSourceKind::Repository,
            path: PathBuf::from("AGENTS.md"),
            content: "AGENTS.md rules".to_string(),
        }];
        let mut discovered_skills = SkillDiscovery::default();
        for name in ["test-skill", "disabled-skill"] {
            discovered_skills.skills.insert(
                name.to_string(),
                Skill {
                    name: name.to_string(),
                    path: PathBuf::from(format!(".agents/skills/{name}/SKILL.md")),
                    frontmatter: BTreeMap::new(),
                    body: String::new(),
                },
            );
        }
        let skills = filter_enabled_skills(
            &discovered_skills,
            &BTreeSet::from(["disabled-skill".to_string()]),
        );
        let agent = AgentSession::new("model", &instructions, &skills).with_context_budget(
            crate::context::ContextBudget {
                enabled: false,
                ..Default::default()
            },
        );
        let cfg = SubagentRunConfig {
            parent_agent: agent,
            provider: provider.clone(),
            parent_tools: ToolRuntime::new(temp.path()).unwrap(),
            parent_cwd: temp.path().to_path_buf(),
            cancellation: AgentCancellation::default(),
            profiles: BTreeMap::new(),
            sessions_root: None,
            depth: 0,
            parent_activity_id: None,
            activity_sender: None,
        };
        run_parallel_subagents(
            ParallelSubagentsArgs {
                concurrency: None,
                tasks: vec![SubagentTask {
                    intent: "inspect".into(),
                    agent: Some("label".into()),
                    identity: None,
                    context: Some("ctx".into()),
                    cwd: None,
                }],
            },
            cfg,
        )
        .unwrap();
        let requests = provider.requests.lock().unwrap();
        assert!(
            requests[0].messages()[0]
                .content
                .contains("AGENTS.md rules")
        );
        assert!(requests[0].messages()[0].content.contains("test-skill"));
        assert!(!requests[0].messages()[0].content.contains("disabled-skill"));
        assert!(
            requests[0].messages()[0]
                .content
                .contains("parallel_subagents")
        );
        assert!(
            requests[0].messages()[1]
                .content
                .contains("Agent label/persona: label")
        );
    }

    #[test]
    fn selected_identity_appends_profile_prompt_to_child_system_only() {
        let temp = tempfile::TempDir::new().unwrap();
        let provider = Arc::new(CountingProvider::new("never"));
        let mut cfg = config(provider.clone(), temp.path());
        cfg.profiles.insert(
            "frontend-dev".to_string(),
            profile("frontend-dev", "PROFILE BODY ONLY FOR FRONTEND"),
        );

        let output = run_parallel_subagents(
            ParallelSubagentsArgs {
                concurrency: Some(1),
                tasks: vec![SubagentTask {
                    intent: "inspect ui".into(),
                    agent: Some("legacy label".into()),
                    identity: Some("frontend-dev".into()),
                    context: None,
                    cwd: None,
                }],
            },
            cfg,
        )
        .unwrap();

        assert_eq!(output.results[0].identity.as_deref(), Some("frontend-dev"));
        let requests = provider.requests.lock().unwrap();
        let system = &requests[0].messages()[0].content;
        assert!(system.contains("PROFILE BODY ONLY FOR FRONTEND"));
        assert!(
            !requests[0].messages()[1]
                .content
                .contains("PROFILE BODY ONLY FOR FRONTEND")
        );
        assert!(
            requests[0].messages()[1]
                .content
                .contains("Agent label/persona: legacy label")
        );
    }

    #[test]
    fn selected_primary_agent_is_excluded_from_subagent_identity_child_prompt() {
        let temp = tempfile::TempDir::new().unwrap();
        let provider = Arc::new(CountingProvider::new("never"));
        let mut cfg = config(provider.clone(), temp.path());
        let primary = crate::primary_agents::PrimaryAgentProfile {
            id: "tars".to_string(),
            name: "TARS".to_string(),
            description: "Tactical".to_string(),
            path: PathBuf::new(),
            prompt: "PRIMARY AGENT SECRET BODY MUST NOT LEAK".to_string(),
        };
        let main_agent = crate::agent_runner::append_primary_agent_to_main_prompt(
            cfg.parent_agent.clone(),
            Some(&primary),
        );
        assert!(
            main_agent
                .system_prompt()
                .contains("PRIMARY AGENT SECRET BODY")
        );
        assert!(
            !cfg.parent_agent
                .system_prompt()
                .contains("PRIMARY AGENT SECRET BODY")
        );
        cfg.profiles.insert(
            "frontend-dev".to_string(),
            profile("frontend-dev", "SUBAGENT IDENTITY BODY"),
        );

        run_parallel_subagents(
            ParallelSubagentsArgs {
                concurrency: Some(1),
                tasks: vec![SubagentTask {
                    intent: "inspect ui".into(),
                    agent: None,
                    identity: Some("frontend-dev".into()),
                    context: None,
                    cwd: None,
                }],
            },
            cfg,
        )
        .unwrap();

        let requests = provider.requests.lock().unwrap();
        let system = &requests[0].messages()[0].content;
        assert!(system.contains("SUBAGENT IDENTITY BODY"), "{system}");
        assert!(!system.contains("PRIMARY AGENT SECRET BODY"), "{system}");
        assert!(
            !requests[0].messages()[1]
                .content
                .contains("PRIMARY AGENT SECRET BODY")
        );
    }

    #[test]
    fn no_identity_preserves_base_child_prompt_without_profiles_or_discovery_metadata() {
        let temp = tempfile::TempDir::new().unwrap();
        let provider = Arc::new(CountingProvider::new("never"));
        let mut cfg = config(provider.clone(), temp.path());
        let base_system_prompt = cfg.parent_agent.system_prompt().to_string();
        cfg.profiles.insert(
            "frontend-dev".to_string(),
            profile("frontend-dev", "PROFILE BODY MUST NOT LEAK"),
        );

        run_parallel_subagents(
            ParallelSubagentsArgs {
                concurrency: Some(1),
                tasks: vec![SubagentTask {
                    intent: "generic".into(),
                    agent: None,
                    identity: None,
                    context: None,
                    cwd: None,
                }],
            },
            cfg,
        )
        .unwrap();

        let requests = provider.requests.lock().unwrap();
        let system = &requests[0].messages()[0].content;
        assert_eq!(system, &base_system_prompt);
        assert!(!system.contains("PROFILE BODY MUST NOT LEAK"));
        assert!(!system.contains("Discoverable subagent identities"));
    }

    #[test]
    fn unknown_identity_fails_without_provider_call() {
        let temp = tempfile::TempDir::new().unwrap();
        let provider = Arc::new(CountingProvider::new("never"));
        let output = run_parallel_subagents(
            ParallelSubagentsArgs {
                concurrency: Some(1),
                tasks: vec![SubagentTask {
                    intent: "generic".into(),
                    agent: None,
                    identity: Some("missing".into()),
                    context: None,
                    cwd: None,
                }],
            },
            config(provider.clone(), temp.path()),
        )
        .unwrap();

        assert_eq!(output.summary.failed, 1);
        assert_eq!(output.results[0].identity.as_deref(), Some("missing"));
        assert!(
            output.results[0]
                .error
                .as_deref()
                .unwrap()
                .contains("identity 'missing' is unavailable")
        );
        assert!(provider.requests.lock().unwrap().is_empty());
    }

    #[test]
    fn failed_subagent_emits_one_failed_task_finish() {
        let temp = tempfile::TempDir::new().unwrap();
        let provider = Arc::new(CountingProvider::new("never"));
        let events: Arc<Mutex<Vec<ActivityEvent>>> = Arc::new(Mutex::new(Vec::new()));
        let captured = Arc::clone(&events);
        let mut cfg = config(provider.clone(), temp.path());
        cfg.activity_sender = Some(Arc::new(move |event| captured.lock().unwrap().push(event)));

        let output = run_parallel_subagents(
            ParallelSubagentsArgs {
                concurrency: Some(1),
                tasks: vec![SubagentTask {
                    intent: "generic".into(),
                    agent: None,
                    identity: Some("missing".into()),
                    context: None,
                    cwd: None,
                }],
            },
            cfg,
        )
        .unwrap();

        assert_eq!(output.summary.failed, 1);
        assert!(provider.requests.lock().unwrap().is_empty());
        let events = events.lock().unwrap();
        assert_eq!(
            events
                .iter()
                .filter(|event| matches!(event, ActivityEvent::Finished { id, status: ActivityStatus::Failed, .. } if id.as_str() == "subagents/g1"))
                .count(),
            1
        );
        assert!(events.iter().any(|event| matches!(event, ActivityEvent::Started { id, status: ActivityStatus::Running, .. } if id.as_str() == "subagents/g1")));
    }

    #[test]
    fn parent_identity_metadata_can_be_appended_without_exposing_bodies_or_mutating_base() {
        let temp = tempfile::TempDir::new().unwrap();
        std::fs::write(
            temp.path().join("frontend.md"),
            "---\nname: Frontend\ndescription: UI work\n---\nSECRET PROFILE BODY\n",
        )
        .unwrap();
        let discovery = profiles::discover_subagent_profiles(temp.path());
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
        let base_prompt = agent.system_prompt().to_string();
        let parent = agent.with_appended_system_prompt(
            &profiles::render_subagent_profiles_prompt(None, &discovery)
                .unwrap()
                .unwrap(),
        );

        assert_eq!(agent.system_prompt(), base_prompt);
        assert!(parent.system_prompt().contains("frontend"));
        assert!(parent.system_prompt().contains("UI work"));
        assert!(!parent.system_prompt().contains("SECRET PROFILE BODY"));
        assert!(
            !agent
                .system_prompt()
                .contains("Discoverable subagent identities")
        );
    }

    #[test]
    fn dispatch_returns_structured_json() {
        let temp = tempfile::TempDir::new().unwrap();
        let provider = Arc::new(CountingProvider::new("never"));
        let result = dispatch_parallel_subagents(
            json!({"tasks":[{"intent":"one","identity":"frontend-dev"}],"concurrency":1}),
            {
                let mut cfg = config(provider, temp.path());
                cfg.profiles.insert(
                    "frontend-dev".to_string(),
                    profile("frontend-dev", "Frontend prompt"),
                );
                cfg
            },
        );
        assert!(result.success, "{}", result.content);
        assert!(result.content.contains("\"id\": \"g1\""));
        assert!(result.content.contains("\"identity\": \"frontend-dev\""));
    }

    #[test]
    fn resolve_child_cwd_allows_absolute_by_default_and_false_rejects_outside() {
        let parent = tempfile::TempDir::new().unwrap();
        let outside = tempfile::TempDir::new().unwrap();

        let allowed = resolve_child_cwd(parent.path(), Some(outside.path()), true).unwrap();
        assert_eq!(allowed, outside.path().canonicalize().unwrap());

        let absolute_err = resolve_child_cwd(parent.path(), Some(outside.path()), false)
            .unwrap_err()
            .to_string();
        assert!(absolute_err.contains("tools.parallel_subagents.absolute_paths"));

        let relative_err = resolve_child_cwd(parent.path(), Some(Path::new("..")), true)
            .unwrap_err()
            .to_string();
        assert!(relative_err.contains("escapes parent cwd"));
    }

    #[test]
    fn subagent_result_references_child_session_artifact() {
        let temp = tempfile::TempDir::new().unwrap();
        let provider = Arc::new(CountingProvider::new("never"));
        let mut cfg = config(provider, temp.path());
        cfg.sessions_root = Some(temp.path().join("sessions"));

        let output = run_parallel_subagents(
            ParallelSubagentsArgs {
                concurrency: None,
                tasks: vec![SubagentTask {
                    intent: "artifact".into(),
                    agent: None,
                    identity: None,
                    context: None,
                    cwd: None,
                }],
            },
            cfg,
        )
        .unwrap();

        let result = &output.results[0];
        assert!(result.session_id.is_some());
        let session_path = result.session_path.as_ref().unwrap();
        assert!(session_path.starts_with(temp.path().join("sessions/subagents")));
        assert!(session_path.exists());
        assert!(
            std::fs::read_to_string(session_path)
                .unwrap()
                .contains("user_input")
        );
    }

    #[test]
    fn subagent_result_includes_changed_files_from_child_write() {
        let temp = tempfile::TempDir::new().unwrap();
        let provider = Arc::new(WritingProvider::new());
        let output = run_parallel_subagents(
            ParallelSubagentsArgs {
                concurrency: None,
                tasks: vec![SubagentTask {
                    intent: "write child file".into(),
                    agent: None,
                    identity: None,
                    context: None,
                    cwd: None,
                }],
            },
            config(provider, temp.path()),
        )
        .unwrap();

        let changed_file = temp.path().join("child.txt").canonicalize().unwrap();
        assert_eq!(
            std::fs::read_to_string(&changed_file).unwrap(),
            "made by child"
        );
        assert_eq!(output.results[0].changed_files, vec![changed_file]);
    }

    #[test]
    fn subagent_task_activity_metadata_includes_identity_and_agent_when_present() {
        let temp = tempfile::TempDir::new().unwrap();
        let provider = Arc::new(CountingProvider::new("never"));
        let events: Arc<Mutex<Vec<ActivityEvent>>> = Arc::new(Mutex::new(Vec::new()));
        let captured = Arc::clone(&events);
        let mut cfg = config(provider, temp.path());
        cfg.profiles.insert(
            "frontend-dev".to_string(),
            profile("frontend-dev", "frontend prompt"),
        );
        cfg.activity_sender = Some(Arc::new(move |event| captured.lock().unwrap().push(event)));

        run_parallel_subagents(
            ParallelSubagentsArgs {
                concurrency: Some(1),
                tasks: vec![SubagentTask {
                    intent: "one".into(),
                    agent: Some("reviewer".into()),
                    identity: Some("frontend-dev".into()),
                    context: None,
                    cwd: None,
                }],
            },
            cfg,
        )
        .unwrap();

        let events = events.lock().unwrap();
        let task_metadata = events
            .iter()
            .find_map(|event| match event {
                ActivityEvent::Started {
                    kind: ActivityKind::SubagentTask,
                    metadata,
                    ..
                } => Some(metadata),
                _ => None,
            })
            .expect("subagent task start event");
        assert_eq!(task_metadata.label, "g1 · one");
        assert_eq!(
            task_metadata.fields,
            vec![
                ("identity".to_string(), "frontend-dev".to_string()),
                ("agent".to_string(), "reviewer".to_string()),
            ]
        );
    }

    #[test]
    fn child_tasks_attach_directly_to_parent_activity_without_synthetic_batch() {
        let temp = tempfile::TempDir::new().unwrap();
        let provider = Arc::new(CountingProvider::new("never"));
        let events: Arc<Mutex<Vec<ActivityEvent>>> = Arc::new(Mutex::new(Vec::new()));
        let captured = Arc::clone(&events);
        let mut cfg = config(provider, temp.path());
        cfg.parent_activity_id = Some(ActivityId::new("tool-parent"));
        cfg.activity_sender = Some(Arc::new(move |event| captured.lock().unwrap().push(event)));

        run_parallel_subagents(
            ParallelSubagentsArgs {
                concurrency: Some(1),
                tasks: vec![SubagentTask {
                    intent: "one".into(),
                    agent: None,
                    identity: None,
                    context: None,
                    cwd: None,
                }],
            },
            cfg,
        )
        .unwrap();

        let events = events.lock().unwrap();
        assert!(!events.iter().any(|event| matches!(
            event,
            ActivityEvent::Started {
                kind: ActivityKind::SubagentBatch,
                ..
            }
        )));
        assert!(events.iter().any(|event| matches!(event, ActivityEvent::Started { id, parent_id: Some(parent), kind: ActivityKind::SubagentTask, .. } if id.as_str() == "tool-parent/g1" && parent.as_str() == "tool-parent")));
        assert!(events.iter().any(|event| matches!(event, ActivityEvent::Finished { id, status: ActivityStatus::Success, .. } if id.as_str() == "tool-parent/g1")));
        assert!(events.iter().any(|event| matches!(event, ActivityEvent::Finished { id, status: ActivityStatus::Success, .. } if id.as_str() == "tool-parent/g1/assistant")));
    }

    #[test]
    fn rejects_empty_task_intent() {
        let temp = tempfile::TempDir::new().unwrap();
        let provider = Arc::new(CountingProvider::new("never"));
        let err = run_parallel_subagents(
            ParallelSubagentsArgs {
                concurrency: None,
                tasks: vec![SubagentTask {
                    intent: "   ".into(),
                    agent: None,
                    identity: None,
                    context: None,
                    cwd: None,
                }],
            },
            config(provider, temp.path()),
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("intent must not be empty"));
    }

    #[test]
    fn rejects_out_of_range_concurrency() {
        for concurrency in [0, 5] {
            let temp = tempfile::TempDir::new().unwrap();
            let provider = Arc::new(CountingProvider::new("never"));
            let err = run_parallel_subagents(
                ParallelSubagentsArgs {
                    concurrency: Some(concurrency),
                    tasks: vec![SubagentTask {
                        intent: "one".into(),
                        agent: None,
                        identity: None,
                        context: None,
                        cwd: None,
                    }],
                },
                config(provider, temp.path()),
            )
            .unwrap_err()
            .to_string();
            assert!(err.contains("concurrency must be between 1 and 4"), "{err}");
        }
    }

    #[test]
    fn child_session_creation_failure_is_reported() {
        let temp = tempfile::TempDir::new().unwrap();
        let provider = Arc::new(CountingProvider::new("never"));
        let mut cfg = config(provider.clone(), temp.path());
        let file_root = temp.path().join("not-a-dir");
        std::fs::write(&file_root, "file").unwrap();
        cfg.sessions_root = Some(file_root);

        let output = run_parallel_subagents(
            ParallelSubagentsArgs {
                concurrency: Some(1),
                tasks: vec![SubagentTask {
                    intent: "artifact".into(),
                    agent: None,
                    identity: None,
                    context: None,
                    cwd: None,
                }],
            },
            cfg,
        )
        .unwrap();

        assert_eq!(output.summary.failed, 1);
        assert_eq!(provider.requests.lock().unwrap().len(), 0);
        let error = output.results[0].error.as_deref().unwrap();
        assert!(error.contains("session creation"), "{error}");
    }

    #[test]
    fn changed_files_reports_successful_write_and_edit_only_sorted_unique() {
        let results = vec![
            ToolResult {
                tool_name: "bash".into(),
                success: true,
                content: String::new(),
                metadata: json!({"path":"z.txt"}),
                display: crate::tools::ToolResultDisplay::default(),
            },
            ToolResult {
                tool_name: "write".into(),
                success: false,
                content: String::new(),
                metadata: json!({"path":"b.txt"}),
                display: crate::tools::ToolResultDisplay::default(),
            },
            ToolResult {
                tool_name: "write".into(),
                success: true,
                content: String::new(),
                metadata: json!({"path":"b.txt"}),
                display: crate::tools::ToolResultDisplay::default(),
            },
            ToolResult {
                tool_name: "edit".into(),
                success: true,
                content: String::new(),
                metadata: json!({"path":"a.txt"}),
                display: crate::tools::ToolResultDisplay::default(),
            },
            ToolResult {
                tool_name: "write".into(),
                success: true,
                content: String::new(),
                metadata: json!({"path":"b.txt"}),
                display: crate::tools::ToolResultDisplay::default(),
            },
        ];
        assert_eq!(
            changed_files_from_tool_results(&results),
            vec![PathBuf::from("a.txt"), PathBuf::from("b.txt")]
        );
    }

    #[test]
    fn nested_parallel_subagents_tool_call_is_rejected() {
        let temp = tempfile::TempDir::new().unwrap();
        let provider = Arc::new(NestedSubagentsProvider::new());
        let output = run_parallel_subagents(
            ParallelSubagentsArgs {
                concurrency: Some(1),
                tasks: vec![SubagentTask {
                    intent: "launch nested".into(),
                    agent: None,
                    identity: None,
                    context: None,
                    cwd: None,
                }],
            },
            config(provider.clone(), temp.path()),
        )
        .unwrap();
        assert_eq!(output.summary.completed, 1);
        let requests = provider.requests.lock().unwrap();
        let all_tool_results = requests
            .iter()
            .flat_map(|request| request.tool_results())
            .collect::<Vec<_>>();
        let nested_result = all_tool_results
            .iter()
            .find(|result| result.call_id == "nested_1")
            .expect("nested tool result");
        assert!(!nested_result.success);
        assert!(nested_result.output.contains("nesting limit"));
    }

    #[test]
    fn child_cwd_write_stays_inside_requested_child_directory() {
        let temp = tempfile::TempDir::new().unwrap();
        std::fs::create_dir(temp.path().join("child-dir")).unwrap();
        let provider = Arc::new(WritingProvider::new());
        let output = run_parallel_subagents(
            ParallelSubagentsArgs {
                concurrency: Some(1),
                tasks: vec![SubagentTask {
                    intent: "write child file".into(),
                    agent: None,
                    identity: None,
                    context: None,
                    cwd: Some(PathBuf::from("child-dir")),
                }],
            },
            config(provider, temp.path()),
        )
        .unwrap();
        let changed_file = temp
            .path()
            .join("child-dir/child.txt")
            .canonicalize()
            .unwrap();
        assert_eq!(
            std::fs::read_to_string(&changed_file).unwrap(),
            "made by child"
        );
        assert_eq!(
            output.results[0].cwd,
            temp.path().join("child-dir").canonicalize().unwrap()
        );
        assert_eq!(output.results[0].changed_files, vec![changed_file]);
    }

    #[test]
    fn resolve_child_cwd_rejects_missing_non_directory_and_symlink_escape() {
        let parent = tempfile::TempDir::new().unwrap();
        let missing = resolve_child_cwd(parent.path(), Some(Path::new("missing")), true)
            .unwrap_err()
            .to_string();
        assert!(
            missing.contains("No such file") || missing.contains("not found"),
            "{missing}"
        );

        std::fs::write(parent.path().join("file-cwd"), "file").unwrap();
        let file_err = resolve_child_cwd(parent.path(), Some(Path::new("file-cwd")), true)
            .unwrap_err()
            .to_string();
        assert!(file_err.contains("not a directory"), "{file_err}");

        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            let outside = tempfile::TempDir::new().unwrap();
            symlink(outside.path(), parent.path().join("escape-link")).unwrap();
            let link_err = resolve_child_cwd(parent.path(), Some(Path::new("escape-link")), true)
                .unwrap_err()
                .to_string();
            assert!(link_err.contains("escapes parent cwd"), "{link_err}");
        }
    }

    #[test]
    fn multiple_child_sessions_are_unique() {
        let temp = tempfile::TempDir::new().unwrap();
        let provider = Arc::new(CountingProvider::new("never"));
        let mut cfg = config(provider, temp.path());
        cfg.sessions_root = Some(temp.path().join("sessions"));
        let output = run_parallel_subagents(
            ParallelSubagentsArgs {
                concurrency: Some(2),
                tasks: vec![
                    SubagentTask {
                        intent: "one".into(),
                        agent: None,
                        identity: None,
                        context: None,
                        cwd: None,
                    },
                    SubagentTask {
                        intent: "two".into(),
                        agent: None,
                        identity: None,
                        context: None,
                        cwd: None,
                    },
                ],
            },
            cfg,
        )
        .unwrap();
        let first = &output.results[0];
        let second = &output.results[1];
        assert!(first.session_id.is_some() && second.session_id.is_some());
        assert_ne!(first.session_id, second.session_id);
        assert_ne!(first.session_path, second.session_path);
        for path in [
            first.session_path.as_ref().unwrap(),
            second.session_path.as_ref().unwrap(),
        ] {
            assert!(path.starts_with(temp.path().join("sessions/subagents")));
            assert!(path.exists());
        }
    }

    #[test]
    fn nesting_cap_rejects_recursive_batches() {
        let temp = tempfile::TempDir::new().unwrap();
        let provider = Arc::new(CountingProvider::new("never"));
        let mut cfg = config(provider, temp.path());
        cfg.depth = MAX_SUBAGENT_DEPTH;
        let err = run_parallel_subagents(
            ParallelSubagentsArgs {
                concurrency: None,
                tasks: vec![SubagentTask {
                    intent: "one".into(),
                    agent: None,
                    identity: None,
                    context: None,
                    cwd: None,
                }],
            },
            cfg,
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("nesting limit"));
    }
}
