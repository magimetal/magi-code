pub(crate) mod profiles;

use crate::{
    agent::cancellation::{AgentCancellation, AgentCancellationHandle},
    agent::{AgentOutputSink, AgentRunRequest, AgentSession},
    hooks::{HookPolicyError, HookRuntime},
    output::{
        ActivityEvent, ActivityId, ActivityKind, ActivityMetadata, ActivitySender, ActivityStatus,
        OutputEvent, ToolStatus,
    },
    providers::{Provider, ProviderSelection},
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
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering as AtomicOrdering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

pub const MAX_SUBAGENT_TASKS: usize = 10;
pub const DEFAULT_SUBAGENT_CONCURRENCY: usize = 4;
pub const MAX_SUBAGENT_CONCURRENCY: usize = 4;
pub const DEFAULT_SUBAGENT_MAX_DEPTH: usize = 2;
pub const MAX_SUBAGENT_MAX_DEPTH: usize = 4;
#[cfg(not(test))]
const SUBAGENT_PROVIDER_STREAM_NO_SEMANTIC_PROGRESS_TIMEOUT: Duration = Duration::from_secs(120);
#[cfg(test)]
const SUBAGENT_PROVIDER_STREAM_NO_SEMANTIC_PROGRESS_TIMEOUT: Duration = Duration::from_millis(40);

const DEFAULT_SCHEDULER_POLL_INTERVAL: Duration = Duration::from_millis(250);
const DEFAULT_SCHEDULER_STALL_AFTER: Duration = Duration::from_secs(300);
const DEFAULT_WORKER_SHUTDOWN_GRACE: Duration = Duration::from_millis(250);
const SUBAGENT_RESULT_OUTPUT_CHAR_LIMIT: usize = 24_000;
const SUBAGENT_RESULT_ERROR_CHAR_LIMIT: usize = 8_000;
const SUBAGENT_TRUNCATION_MARKER: &str = "\n[subagent result truncated: original_chars=";

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct SubagentTask {
    pub intent: String,
    pub agent: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total_tokens: Option<u64>,
    pub changed_files: Vec<PathBuf>,
    pub output: String,
    pub output_truncated: bool,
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total_tokens: Option<u64>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ParallelSubagentsOutput {
    pub summary: ParallelSubagentsSummary,
    pub results: Vec<SubagentTaskResult>,
}

pub(crate) type SubagentProviderResolver =
    Arc<dyn Fn(&ProviderSelection, &Path) -> anyhow::Result<Arc<dyn Provider>> + Send + Sync>;

#[derive(Clone)]
pub(crate) struct SubagentProviderOverride {
    paths: crate::config::McPaths,
    resolve_provider: SubagentProviderResolver,
}

impl SubagentProviderOverride {
    pub(crate) fn new(
        paths: crate::config::McPaths,
        resolve_provider: SubagentProviderResolver,
    ) -> Self {
        Self {
            paths,
            resolve_provider,
        }
    }
}

#[derive(Clone)]
pub struct SubagentRunConfig {
    pub parent_agent: AgentSession,
    pub provider: Arc<dyn Provider>,
    pub provider_override: Option<SubagentProviderOverride>,
    pub parent_tools: ToolRuntime,
    pub parent_cwd: PathBuf,
    pub cancellation: AgentCancellation,
    pub profiles: BTreeMap<String, profiles::SubagentProfile>,
    pub subagent_profiles_prompt: Option<String>,
    pub sessions_root: Option<PathBuf>,
    pub depth: usize,
    pub parent_activity_id: Option<ActivityId>,
    pub activity_sender: Option<ActivitySender>,
    pub inherited_hooks: Option<HookRuntime>,
}

pub fn dispatch_parallel_subagents(arguments: Value, config: SubagentRunConfig) -> ToolResult {
    match serde_json::from_value::<ParallelSubagentsArgs>(arguments)
        .map_err(anyhow::Error::from)
        .and_then(|args| run_parallel_subagents(args, config))
    {
        Ok(mut output) => {
            truncate_parallel_subagents_output(&mut output);
            ToolResult {
                tool_name: tool_name::PARALLEL_SUBAGENTS.to_string(),
                success: output.summary.failed == 0,
                content: serde_json::to_string_pretty(&output).unwrap_or_else(|_| "{}".to_string()),
                metadata: json!({(meta::SUMMARY): output.summary}),
                display: ToolResultDisplay::default(),
            }
        }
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
    run_parallel_subagents_with_wait(args, config, SchedulerWaitConfig::default())
}

fn run_parallel_subagents_with_wait(
    args: ParallelSubagentsArgs,
    config: SubagentRunConfig,
    wait: SchedulerWaitConfig,
) -> anyhow::Result<ParallelSubagentsOutput> {
    if config.depth >= config.parent_tools.parallel_subagents_max_depth() {
        anyhow::bail!(
            "parallel_subagents nesting limit reached (depth {}, max_depth {})",
            config.depth,
            config.parent_tools.parallel_subagents_max_depth()
        );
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
    let mut scheduler =
        SubagentScheduler::new(args.tasks, concurrency, config.clone(), batch_id.clone())?;
    scheduler.wait = wait;
    let result = scheduler.run();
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

#[derive(Debug, Clone)]
struct PreparedSubagentTask {
    index: usize,
    id: String,
    task: SubagentTask,
    cwd: PathBuf,
    cancellation: AgentCancellation,
    cancel_handle: AgentCancellationHandle,
}

type SharedTaskQueue = Arc<Mutex<std::vec::IntoIter<PreparedSubagentTask>>>;
#[cfg(test)]
type SharedTaskResults = Arc<Mutex<Vec<Option<SubagentTaskResult>>>>;

#[derive(Clone, Copy)]
struct SchedulerWaitConfig {
    poll_interval: Duration,
    stall_after: Duration,
}

impl Default for SchedulerWaitConfig {
    fn default() -> Self {
        Self {
            poll_interval: DEFAULT_SCHEDULER_POLL_INTERVAL,
            stall_after: DEFAULT_SCHEDULER_STALL_AFTER,
        }
    }
}

#[derive(Clone)]
struct TaskActivityFinisher {
    finished: Arc<AtomicBool>,
}

impl TaskActivityFinisher {
    fn new() -> Self {
        Self {
            finished: Arc::new(AtomicBool::new(false)),
        }
    }

    fn finish(&self, config: &SubagentRunConfig, id: ActivityId, status: ActivityStatus) {
        if !self.finished.swap(true, AtomicOrdering::SeqCst) {
            emit_activity(
                config,
                ActivityEvent::Finished {
                    id,
                    status,
                    metadata: None,
                },
            );
        }
    }
}

struct SchedulerTaskState {
    prepared: PreparedSubagentTask,
    session_id: Option<String>,
    session_path: Option<PathBuf>,
    last_progress: Option<Instant>,
    completed: bool,
    finisher: TaskActivityFinisher,
    cancel_handle: AgentCancellationHandle,
}

enum WorkerEvent {
    TaskStarted {
        index: usize,
    },
    TaskSession {
        index: usize,
        session_id: String,
        session_path: PathBuf,
    },
    TaskProgress {
        index: usize,
        at: Instant,
    },
    TaskFinished {
        index: usize,
        result: Box<SubagentTaskResult>,
    },
    WorkerFailed(String),
}

struct SchedulerTaskReporter {
    index: usize,
    sender: mpsc::Sender<WorkerEvent>,
}

impl SchedulerTaskReporter {
    fn progress(&self) {
        let _ = self.sender.send(WorkerEvent::TaskProgress {
            index: self.index,
            at: Instant::now(),
        });
    }

    fn session(&self, session_id: String, session_path: PathBuf) {
        let _ = self.sender.send(WorkerEvent::TaskSession {
            index: self.index,
            session_id,
            session_path,
        });
    }
}

struct SubagentScheduler {
    queue: SharedTaskQueue,
    states: Vec<SchedulerTaskState>,
    concurrency: usize,
    config: SubagentRunConfig,
    batch_id: ActivityId,
    wait: SchedulerWaitConfig,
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
                let (cancellation, cancel_handle) = config.cancellation.child_token();
                Ok(PreparedSubagentTask {
                    index,
                    id: format!("g{}", index + 1),
                    task,
                    cwd,
                    cancellation,
                    cancel_handle,
                })
            })
            .collect::<anyhow::Result<Vec<_>>>()?;

        let states = prepared
            .iter()
            .cloned()
            .map(|prepared| {
                let cancel_handle = prepared.cancel_handle.clone();
                SchedulerTaskState {
                    prepared,
                    session_id: None,
                    session_path: None,
                    last_progress: None,
                    completed: false,
                    finisher: TaskActivityFinisher::new(),
                    cancel_handle,
                }
            })
            .collect();

        Ok(Self {
            concurrency,
            states,
            queue: Arc::new(Mutex::new(prepared.into_iter())),
            config,
            batch_id,
            wait: SchedulerWaitConfig::default(),
        })
    }

    fn run(mut self) -> anyhow::Result<ParallelSubagentsOutput> {
        let (sender, receiver) = mpsc::channel();
        let mut workers = Vec::new();
        for _ in 0..self.concurrency {
            workers.push(Self::spawn_worker(
                Arc::clone(&self.queue),
                self.config.clone(),
                self.batch_id.clone(),
                sender.clone(),
                self.states
                    .iter()
                    .map(|state| state.finisher.clone())
                    .collect(),
            ));
        }
        drop(sender);

        let mut results = vec![None; self.states.len()];
        let mut remaining = self.states.len();
        let mut worker_error = None;
        let mut observed_stall = false;

        while remaining > 0 {
            if self.config.cancellation.is_canceled() {
                self.cancel_unfinished_tasks();
                self.config.cancellation.check()?;
            }
            match receiver.recv_timeout(self.wait.poll_interval) {
                Ok(event) => {
                    if let Err(error) = self.apply_worker_event(event, &mut results, &mut remaining)
                        && worker_error.is_none()
                    {
                        worker_error = Some(error);
                    }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
            observed_stall |= self.fail_stalled_tasks(&mut results, &mut remaining)?;
            if observed_stall && self.no_active_unfinished_tasks() {
                self.fail_unstarted_tasks(&mut results, &mut remaining)?;
            }
        }

        self.config.cancellation.check()?;
        if observed_stall && !self.wait_for_worker_shutdown(&mut workers, &receiver, &mut results) {
            annotate_shutdown_pending(&mut results);
        }
        if let Some(error) = worker_error {
            return Err(error);
        }
        let results = results
            .into_iter()
            .enumerate()
            .map(|(index, result)| {
                result.ok_or_else(|| anyhow::anyhow!("subagent result missing at index {index}"))
            })
            .collect::<anyhow::Result<Vec<_>>>()?;
        Ok(output_from_results(results))
    }

    fn spawn_worker(
        queue: SharedTaskQueue,
        config: SubagentRunConfig,
        batch_id: ActivityId,
        sender: mpsc::Sender<WorkerEvent>,
        finishers: Vec<TaskActivityFinisher>,
    ) -> thread::JoinHandle<()> {
        thread::spawn(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                Self::run_worker(queue, config, batch_id, sender.clone(), finishers)
            }));
            match result {
                Ok(Ok(())) => {}
                Ok(Err(error)) => {
                    let _ = sender.send(WorkerEvent::WorkerFailed(error.to_string()));
                }
                Err(_) => {
                    let _ = sender.send(WorkerEvent::WorkerFailed(
                        "subagent worker panicked".to_string(),
                    ));
                }
            }
        })
    }

    fn wait_for_worker_shutdown(
        &mut self,
        workers: &mut Vec<thread::JoinHandle<()>>,
        receiver: &mpsc::Receiver<WorkerEvent>,
        results: &mut [Option<SubagentTaskResult>],
    ) -> bool {
        let deadline = Instant::now() + DEFAULT_WORKER_SHUTDOWN_GRACE;
        let mut remaining = usize::MAX;
        while Instant::now() < deadline {
            while let Ok(event) = receiver.try_recv() {
                let _ = self.apply_worker_event(event, results, &mut remaining);
            }
            join_finished_workers(workers);
            if workers.is_empty() {
                return true;
            }
            thread::sleep(self.wait.poll_interval.min(Duration::from_millis(10)));
        }
        join_finished_workers(workers);
        workers.is_empty()
    }

    fn run_worker(
        queue: SharedTaskQueue,
        config: SubagentRunConfig,
        batch_id: ActivityId,
        sender: mpsc::Sender<WorkerEvent>,
        finishers: Vec<TaskActivityFinisher>,
    ) -> anyhow::Result<()> {
        loop {
            config.cancellation.check()?;
            let Some(prepared) = Self::next_task(&queue)? else {
                break;
            };
            if prepared.cancellation.is_canceled() {
                continue;
            }
            let index = prepared.index;
            let _ = sender.send(WorkerEvent::TaskStarted { index });
            let reporter = SchedulerTaskReporter {
                index,
                sender: sender.clone(),
            };
            let result = run_one_subagent(SubagentRunInput {
                id: prepared.id,
                task: prepared.task,
                cwd: prepared.cwd,
                config: &config,
                cancellation: prepared.cancellation,
                batch_id: &batch_id,
                reporter: Some(reporter),
                finisher: finishers[index].clone(),
            });
            let _ = sender.send(WorkerEvent::TaskFinished {
                index,
                result: Box::new(result),
            });
            config.cancellation.check()?;
        }
        Ok(())
    }

    fn apply_worker_event(
        &mut self,
        event: WorkerEvent,
        results: &mut [Option<SubagentTaskResult>],
        remaining: &mut usize,
    ) -> anyhow::Result<()> {
        match event {
            WorkerEvent::TaskStarted { index } => {
                let state = self.state_mut(index)?;
                state.last_progress = Some(Instant::now());
            }
            WorkerEvent::TaskSession {
                index,
                session_id,
                session_path,
            } => {
                let state = self.state_mut(index)?;
                state.session_id = Some(session_id);
                state.session_path = Some(session_path);
                state.last_progress = Some(Instant::now());
            }
            WorkerEvent::TaskProgress { index, at } => {
                self.state_mut(index)?.last_progress = Some(at);
            }
            WorkerEvent::TaskFinished { index, result } => {
                let state = self.state_mut(index)?;
                if !state.completed {
                    state.completed = true;
                    results[index] = Some(*result);
                    *remaining = remaining.saturating_sub(1);
                }
            }
            WorkerEvent::WorkerFailed(error) => return Err(anyhow::anyhow!(error)),
        }
        Ok(())
    }

    fn fail_stalled_tasks(
        &mut self,
        results: &mut [Option<SubagentTaskResult>],
        remaining: &mut usize,
    ) -> anyhow::Result<bool> {
        let mut failed_any = false;
        let now = Instant::now();
        for index in 0..self.states.len() {
            let Some(last_progress) = self.states[index].last_progress else {
                continue;
            };
            if self.states[index].completed
                || now.duration_since(last_progress) < self.wait.stall_after
            {
                continue;
            }
            let elapsed = now.duration_since(last_progress);
            let error = format!(
                "subagent stalled with no activity for {}",
                format_duration(elapsed)
            );
            self.fail_task(index, error, results, remaining)?;
            failed_any = true;
        }
        Ok(failed_any)
    }

    fn fail_unstarted_tasks(
        &mut self,
        results: &mut [Option<SubagentTaskResult>],
        remaining: &mut usize,
    ) -> anyhow::Result<()> {
        for index in 0..self.states.len() {
            if self.states[index].completed || self.states[index].last_progress.is_some() {
                continue;
            }
            self.fail_task(
                index,
                "subagent did not start before scheduler workers stalled".to_string(),
                results,
                remaining,
            )?;
        }
        Ok(())
    }

    fn no_active_unfinished_tasks(&self) -> bool {
        self.states
            .iter()
            .filter(|state| !state.completed)
            .all(|state| state.last_progress.is_none())
    }

    fn cancel_unfinished_tasks(&mut self) {
        for state in &mut self.states {
            if !state.completed {
                state.cancel_handle.cancel();
            }
        }
    }

    fn fail_task(
        &mut self,
        index: usize,
        error: String,
        results: &mut [Option<SubagentTaskResult>],
        remaining: &mut usize,
    ) -> anyhow::Result<()> {
        let config = self.config.clone();
        let batch_id = self.batch_id.clone();
        let state = self.state_mut(index)?;
        if state.completed {
            return Ok(());
        }
        state.completed = true;
        state.cancel_handle.cancel();
        let task_activity_id = ActivityId::new(format!(
            "{}/{}",
            batch_id.as_str(),
            state.prepared.id.as_str()
        ));
        state
            .finisher
            .finish(&config, task_activity_id, ActivityStatus::Failed);
        results[index] = Some(failed_result_with_session(
            state.prepared.id.clone(),
            state.prepared.task.clone(),
            state.prepared.cwd.clone(),
            state.session_id.clone(),
            state.session_path.clone(),
            error,
        ));
        *remaining = remaining.saturating_sub(1);
        Ok(())
    }

    fn state_mut(&mut self, index: usize) -> anyhow::Result<&mut SchedulerTaskState> {
        self.states
            .get_mut(index)
            .ok_or_else(|| anyhow::anyhow!("subagent task index out of bounds: {index}"))
    }

    fn next_task(queue: &SharedTaskQueue) -> anyhow::Result<Option<PreparedSubagentTask>> {
        queue
            .lock()
            .map_err(|_| anyhow::anyhow!("subagent queue mutex poisoned"))
            .map(|mut queue| queue.next())
    }

    #[cfg(test)]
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

    #[cfg(test)]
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

fn annotate_shutdown_pending(results: &mut [Option<SubagentTaskResult>]) {
    for result in results.iter_mut().flatten() {
        if result.status != SubagentStatus::Failed {
            continue;
        }
        let Some(error) = &mut result.error else {
            continue;
        };
        if error.contains("worker still shutting down") {
            continue;
        }
        error.push_str("; cancellation requested and worker still shutting down");
    }
}

fn join_finished_workers(workers: &mut Vec<thread::JoinHandle<()>>) {
    let mut index = 0;
    while index < workers.len() {
        if workers[index].is_finished() {
            let handle = workers.swap_remove(index);
            let _ = handle.join();
        } else {
            index += 1;
        }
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
    let total_tokens = results
        .iter()
        .map(|result| result.total_tokens)
        .try_fold(0_u64, |total, tokens| {
            tokens.map(|tokens| total.saturating_add(tokens))
        });
    ParallelSubagentsOutput {
        summary: ParallelSubagentsSummary {
            total: results.len(),
            completed,
            failed,
            total_tokens,
        },
        results,
    }
}

fn truncate_parallel_subagents_output(output: &mut ParallelSubagentsOutput) {
    for result in &mut output.results {
        let output_was_truncated =
            truncate_string_field(&mut result.output, SUBAGENT_RESULT_OUTPUT_CHAR_LIMIT);
        let error_was_truncated = result
            .error
            .as_mut()
            .is_some_and(|error| truncate_string_field(error, SUBAGENT_RESULT_ERROR_CHAR_LIMIT));
        result.output_truncated |= output_was_truncated || error_was_truncated;
    }
}

fn truncate_string_field(value: &mut String, char_limit: usize) -> bool {
    let char_count = value.chars().count();
    if char_count <= char_limit {
        return false;
    }
    let marker = format!("{SUBAGENT_TRUNCATION_MARKER}{char_count} limit={char_limit}]");
    let keep = char_limit.saturating_sub(marker.chars().count());
    let mut truncated = value.chars().take(keep).collect::<String>();
    truncated.push_str(&marker);
    *value = truncated;
    true
}

struct SubagentRunInput<'a> {
    id: String,
    task: SubagentTask,
    cwd: PathBuf,
    config: &'a SubagentRunConfig,
    cancellation: AgentCancellation,
    batch_id: &'a ActivityId,
    reporter: Option<SchedulerTaskReporter>,
    finisher: TaskActivityFinisher,
}

fn run_one_subagent(input: SubagentRunInput<'_>) -> SubagentTaskResult {
    let SubagentRunInput {
        id,
        task,
        cwd,
        config,
        cancellation,
        batch_id,
        reporter,
        finisher,
    } = input;
    let task_activity_id = ActivityId::new(format!("{}/{}", batch_id.as_str(), id));
    emit_activity(
        config,
        ActivityEvent::Started {
            id: task_activity_id.clone(),
            parent_id: Some(batch_id.clone()),
            kind: ActivityKind::SubagentTask,
            status: ActivityStatus::Running,
            metadata: subagent_task_activity_metadata(&id, &task, config.depth + 1),
        },
    );
    let child_run = match child_agent_for_task(&task, &cwd, config) {
        Ok(run) => run,
        Err(error) => {
            return finish_failed_subagent(FailedSubagentInput {
                config,
                task_activity_id,
                id,
                task,
                cwd,
                error: error.to_string(),
                finisher: &finisher,
                session: None,
            });
        }
    };
    let session = match config.sessions_root.as_ref() {
        Some(root) => match SessionManager::new(root.join("subagents")).create() {
            Ok(session) => Some(session),
            Err(error) => {
                return finish_failed_subagent(FailedSubagentInput {
                    config,
                    task_activity_id,
                    id,
                    task,
                    cwd,
                    error: format!("subagent session creation failed: {error}"),
                    finisher: &finisher,
                    session: None,
                });
            }
        },
        None => None,
    };
    if let (Some(reporter), Some(session)) = (&reporter, &session) {
        reporter.session(session.id().to_string(), session.path().to_path_buf());
        reporter.progress();
    }
    let prompt = subagent_prompt(&id, &task);
    let mut tools = match config
        .parent_tools
        .clone_for_cwd_with_subagent_depth(&cwd, config.depth + 1)
    {
        Ok(tools) => tools,
        Err(error) => {
            return finish_failed_subagent(FailedSubagentInput {
                config,
                task_activity_id,
                id,
                task,
                cwd,
                error: error.to_string(),
                finisher: &finisher,
                session: session.as_ref(),
            });
        }
    };
    let request_agent = if tools.parallel_subagents_schema_enabled()
        && let Some(subagent_profiles_prompt) = &config.subagent_profiles_prompt
    {
        child_run
            .agent
            .with_appended_system_prompt(subagent_profiles_prompt)
    } else {
        child_run.agent.clone()
    };
    let child_config = SubagentRunConfig {
        parent_agent: child_run.agent.clone(),
        provider: Arc::clone(&child_run.provider),
        provider_override: config.provider_override.clone(),
        parent_tools: tools.clone(),
        parent_cwd: cwd.clone(),
        cancellation: cancellation.clone(),
        profiles: config.profiles.clone(),
        subagent_profiles_prompt: if tools.parallel_subagents_schema_enabled() {
            config.subagent_profiles_prompt.clone()
        } else {
            None
        },
        sessions_root: config.sessions_root.clone(),
        depth: config.depth + 1,
        parent_activity_id: Some(task_activity_id.clone()),
        activity_sender: config.activity_sender.clone(),
        inherited_hooks: config.inherited_hooks.clone(),
    };
    tools = tools.with_parallel_subagents(move |arguments, context| {
        let mut config = child_config.clone();
        config.parent_activity_id = context.parent_activity_id;
        config.activity_sender = context.activity_sender;
        dispatch_parallel_subagents(arguments, config)
    });
    let child_hooks = match config.inherited_hooks.as_ref() {
        Some(hooks) => match hooks.clone_for_cwd(&cwd) {
            Ok(hooks) => Some(hooks),
            Err(error) => {
                return finish_failed_subagent(FailedSubagentInput {
                    config,
                    task_activity_id,
                    id,
                    task,
                    cwd,
                    error: format!("subagent inherited hook setup failed: {error}"),
                    finisher: &finisher,
                    session: session.as_ref(),
                });
            }
        },
        None => None,
    };
    let mut child_sink = SubagentActivitySink {
        parent_id: task_activity_id.clone(),
        activity_sender: config.activity_sender.clone(),
        assistant_id: ActivityId::new(format!("{}/assistant", task_activity_id.as_str())),
        assistant_started: false,
        reasoning_summary_group_count: 0,
        reasoning_summary_group_lines: Vec::new(),
        progress_reporter: reporter
            .map(|reporter| Arc::new(move || reporter.progress()) as Arc<dyn Fn() + Send + Sync>),
        cancellation: cancellation.clone(),
    };
    let run_result = request_agent.run_print_with_tools_streaming_output_cancellable(
        child_run.provider.as_ref(),
        AgentRunRequest {
            prompt: &prompt,
            tools: Some(&tools),
            hooks: child_hooks.as_ref(),
            session: session.as_ref(),
            cwd: &cwd,
            output_sink: Some(&mut child_sink),
            cancellation,
            session_title_job: None,
            semantic_progress_timeout: Some(SUBAGENT_PROVIDER_STREAM_NO_SEMANTIC_PROGRESS_TIMEOUT),
            invocation_mode: crate::output::InvocationMode::Subagent,
            agent_id: task.identity.clone().or_else(|| task.agent.clone()),
            herdr_reporter: None,
        },
    );
    match run_result {
        Ok(output) => {
            child_sink.finish_assistant(ActivityStatus::Success);
            finisher.finish(config, task_activity_id, ActivityStatus::Success);
            let mut output_text = output.text;
            let output_truncated =
                truncate_string_field(&mut output_text, SUBAGENT_RESULT_OUTPUT_CHAR_LIMIT);
            SubagentTaskResult {
                id,
                status: SubagentStatus::Completed,
                intent: task.intent,
                agent: task.agent,
                identity: task.identity,
                cwd,
                session_id: session.as_ref().map(|session| session.id().to_string()),
                session_path: session.as_ref().map(|session| session.path().to_path_buf()),
                total_tokens: output.total_tokens,
                changed_files: changed_files_from_tool_results(&output.tool_results),
                output: output_text,
                output_truncated,
                error: None,
            }
        }
        Err(error) => {
            child_sink.finish_assistant(ActivityStatus::Failed);
            let error = error.downcast_ref::<HookPolicyError>().map_or_else(
                || error.to_string(),
                |hook_error| hook_error.parent_safe_summary().to_string(),
            );
            finish_failed_subagent(FailedSubagentInput {
                config,
                task_activity_id,
                id,
                task,
                cwd,
                error: error.to_string(),
                finisher: &finisher,
                session: session.as_ref(),
            })
        }
    }
}

fn subagent_task_activity_metadata(
    id: &str,
    task: &SubagentTask,
    depth: usize,
) -> ActivityMetadata {
    let mut metadata = ActivityMetadata::new(format!("{} · depth {} · {}", id, depth, task.intent));
    metadata.detail = Some(subagent_prompt(id, task));
    metadata
        .fields
        .push(("depth".to_string(), depth.to_string()));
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

struct ChildAgentRun {
    agent: AgentSession,
    provider: Arc<dyn Provider>,
}

fn child_agent_for_task(
    task: &SubagentTask,
    cwd: &Path,
    config: &SubagentRunConfig,
) -> anyhow::Result<ChildAgentRun> {
    let Some(identity) = task.identity.as_deref() else {
        return Ok(ChildAgentRun {
            agent: config.parent_agent.clone(),
            provider: Arc::clone(&config.provider),
        });
    };
    let identity = profiles::validate_subagent_identity_id(identity)?;
    let profile = config.profiles.get(&identity).ok_or_else(|| {
        anyhow::anyhow!(
            "subagent identity '{identity}' is unavailable: no matching profile found under $MC_HOME/subagents"
        )
    })?;
    let agent = config
        .parent_agent
        .with_appended_system_prompt(&profile.prompt);
    child_agent_with_profile_overrides(agent, profile, cwd, config)
}

fn child_agent_with_profile_overrides(
    mut agent: AgentSession,
    profile: &profiles::SubagentProfile,
    cwd: &Path,
    config: &SubagentRunConfig,
) -> anyhow::Result<ChildAgentRun> {
    let mut provider = Arc::clone(&config.provider);
    if let Some(model) = &profile.model {
        let override_context = config.provider_override.as_ref().ok_or_else(|| {
            anyhow::anyhow!(
                "subagent provider/model overrides are unavailable in this execution context"
            )
        })?;
        let selection = ProviderSelection {
            provider: model.provider.clone(),
            model: model.model.clone(),
        };
        provider = (override_context.resolve_provider)(&selection, cwd)?;
        let reasoning_supported = subagent_model_supports_reasoning(
            &override_context.paths,
            &selection.provider,
            &selection.model,
        );
        agent = agent.with_provider_model_reasoning(
            selection.provider,
            selection.model,
            reasoning_supported,
            profile.reasoning,
        );
    } else if let Some(reasoning) = profile.reasoning {
        agent = agent.with_reasoning_override(reasoning);
    }
    Ok(ChildAgentRun { agent, provider })
}

fn subagent_model_supports_reasoning(
    paths: &crate::config::McPaths,
    provider: &str,
    model: &str,
) -> bool {
    crate::model_catalog::cached_model_supports_reasoning_effort(paths, provider, model)
        .unwrap_or_else(|| crate::thinking::supports_explicit_reasoning(provider, model))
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
    reasoning_summary_group_count: usize,
    reasoning_summary_group_lines: Vec<String>,
    progress_reporter: Option<Arc<dyn Fn() + Send + Sync>>,
    cancellation: AgentCancellation,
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

    fn emit_reasoning_summary_lines(&mut self, text: &str) -> anyhow::Result<()> {
        let lines = text
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(str::to_string)
            .collect::<Vec<_>>();
        if lines.is_empty() {
            return Ok(());
        }

        if self.reasoning_summary_group_lines.is_empty() {
            self.reasoning_summary_group_count += 1;
        }
        self.reasoning_summary_group_lines.extend(lines);

        let line_count = self.reasoning_summary_group_lines.len();
        let mut metadata = ActivityMetadata::new(format!("reasoning summaries ×{line_count}"));
        metadata.detail = Some(numbered_reasoning_lines(
            &self.reasoning_summary_group_lines,
        ));
        self.emit_activity_event_raw(ActivityEvent::Started {
            id: ActivityId::new(format!(
                "{}/reasoning/{}",
                self.parent_id.as_str(),
                self.reasoning_summary_group_count
            )),
            parent_id: Some(self.parent_id.clone()),
            kind: ActivityKind::Assistant,
            status: ActivityStatus::Success,
            metadata,
        })?;
        Ok(())
    }

    fn close_reasoning_summary_group(&mut self) {
        self.reasoning_summary_group_lines.clear();
    }

    fn emit_activity_event_raw(&mut self, event: ActivityEvent) -> anyhow::Result<()> {
        if self.cancellation.is_canceled() {
            return Ok(());
        }
        if let Some(progress) = &self.progress_reporter {
            progress();
        }
        if let Some(sender) = &self.activity_sender {
            sender(event);
        }
        Ok(())
    }
}

impl AgentOutputSink for SubagentActivitySink {
    fn assistant_delta(&mut self, text: &str) -> anyhow::Result<()> {
        if self.cancellation.is_canceled() {
            return Ok(());
        }
        self.close_reasoning_summary_group();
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
        if self.cancellation.is_canceled() {
            return Ok(());
        }
        match event {
            OutputEvent::ToolStarted { .. } => {
                self.close_reasoning_summary_group();
                Ok(())
            }
            OutputEvent::ToolResult {
                call,
                result,
                summary,
            } => {
                self.close_reasoning_summary_group();
                let preview = format_tool_activity_detail_block(&call, &result);
                let status = match summary.status {
                    ToolStatus::Running => ActivityStatus::Running,
                    ToolStatus::Writing => ActivityStatus::Writing,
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
            OutputEvent::ThinkingSummaryComplete { text } => {
                self.emit_reasoning_summary_lines(&text)
            }
            OutputEvent::ContextUsage {
                current_tokens,
                max_tokens,
                reasoning_tokens,
                source,
                request_sequence,
            } => self.activity_event(ActivityEvent::UsageUpdate {
                id: self.parent_id.clone(),
                current_tokens,
                max_tokens,
                reasoning_tokens,
                source,
                request_sequence,
            }),
            OutputEvent::ThinkingSummaryDelta { .. } => Ok(()),
            OutputEvent::SessionHeader { .. }
            | OutputEvent::UserPrompt { .. }
            | OutputEvent::BashCommand { .. }
            | OutputEvent::Diagnostic { .. }
            | OutputEvent::HookDiagnostic { .. }
            | OutputEvent::AssistantComplete { .. } => {
                self.close_reasoning_summary_group();
                Ok(())
            }
        }
    }

    fn activity_event(&mut self, event: ActivityEvent) -> anyhow::Result<()> {
        if !matches!(event, ActivityEvent::UsageUpdate { .. }) {
            self.close_reasoning_summary_group();
        }
        self.emit_activity_event_raw(event)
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

fn numbered_reasoning_lines(lines: &[String]) -> String {
    lines
        .iter()
        .enumerate()
        .map(|(index, line)| format!("{}. {line}", index + 1))
        .collect::<Vec<_>>()
        .join("\n")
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

struct FailedSubagentInput<'a> {
    config: &'a SubagentRunConfig,
    task_activity_id: ActivityId,
    id: String,
    task: SubagentTask,
    cwd: PathBuf,
    error: String,
    finisher: &'a TaskActivityFinisher,
    session: Option<&'a crate::sessions::Session>,
}

fn finish_failed_subagent(input: FailedSubagentInput<'_>) -> SubagentTaskResult {
    let result = failed_result_with_session(
        input.id,
        input.task,
        input.cwd,
        input.session.map(|session| session.id().to_string()),
        input.session.map(|session| session.path().to_path_buf()),
        input.error,
    );
    input
        .finisher
        .finish(input.config, input.task_activity_id, ActivityStatus::Failed);
    result
}

#[cfg(test)]
fn failed_result(
    id: String,
    task: SubagentTask,
    cwd: PathBuf,
    error: String,
) -> SubagentTaskResult {
    failed_result_with_session(id, task, cwd, None, None, error)
}

fn failed_result_with_session(
    id: String,
    task: SubagentTask,
    cwd: PathBuf,
    session_id: Option<String>,
    session_path: Option<PathBuf>,
    error: String,
) -> SubagentTaskResult {
    SubagentTaskResult {
        id,
        status: SubagentStatus::Failed,
        intent: task.intent,
        agent: task.agent,
        identity: task.identity,
        cwd,
        session_id,
        session_path,
        total_tokens: None,
        changed_files: Vec::new(),
        output: String::new(),
        output_truncated: false,
        error: Some(error),
    }
}

fn format_duration(duration: Duration) -> String {
    format!("{:.3}s", duration.as_secs_f64())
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
        config::{HookDefinition, HookFailurePolicy, HookSettings},
        instructions::{InstructionFile, InstructionSourceKind},
        providers::{ProviderEvent, ProviderRequest, ToolCall, Usage},
        skills::{Skill, SkillDiscovery, filter_enabled_skills},
    };
    use serde_json::json;
    use std::{
        collections::{BTreeMap, BTreeSet},
        sync::atomic::{AtomicBool, AtomicUsize, Ordering},
        time::Duration,
    };

    #[test]
    fn subagent_activity_sink_emits_context_usage_for_task() {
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
            reasoning_summary_group_count: 0,
            reasoning_summary_group_lines: Vec::new(),
            progress_reporter: None,
            cancellation: AgentCancellation::default(),
        };

        sink.output_event(OutputEvent::ContextUsage {
            current_tokens: 12_345,
            max_tokens: 128_000,
            reasoning_tokens: Some(99),
            source: crate::output::ContextUsageSource::ProviderExact,
            request_sequence: 7,
        })
        .unwrap();

        let events = events.lock().unwrap();
        assert_eq!(events.len(), 1);
        assert!(matches!(
            &events[0],
            ActivityEvent::UsageUpdate {
                id,
                current_tokens: 12_345,
                max_tokens: 128_000,
                reasoning_tokens: Some(99),
                source: crate::output::ContextUsageSource::ProviderExact,
                request_sequence: 7,
            } if id.as_str() == "task-g1"
        ));
    }

    #[test]
    fn subagent_activity_sink_groups_consecutive_reasoning_summary_lines() {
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
            reasoning_summary_group_count: 0,
            reasoning_summary_group_lines: Vec::new(),
            progress_reporter: None,
            cancellation: AgentCancellation::default(),
        };

        sink.output_event(OutputEvent::ThinkingSummaryComplete {
            text: "checked inputs\nverified output".to_string(),
        })
        .unwrap();
        sink.output_event(OutputEvent::ContextUsage {
            current_tokens: 12,
            max_tokens: 100,
            reasoning_tokens: None,
            source: crate::output::ContextUsageSource::ProviderExact,
            request_sequence: 1,
        })
        .unwrap();
        sink.output_event(OutputEvent::ThinkingSummaryComplete {
            text: "planned fix".to_string(),
        })
        .unwrap();

        let events = events.lock().unwrap();
        assert_eq!(events.len(), 3);
        assert!(matches!(events[1], ActivityEvent::UsageUpdate { .. }));
        assert!(matches!(
            &events[0],
            ActivityEvent::Started {
                id,
                parent_id: Some(parent_id),
                kind: ActivityKind::Assistant,
                status: ActivityStatus::Success,
                metadata,
            } if id.as_str() == "task-g1/reasoning/1"
                && parent_id.as_str() == "task-g1"
                && metadata.label == "reasoning summaries ×2"
                && metadata.detail.as_deref() == Some("1. checked inputs\n2. verified output")
        ));
        assert!(matches!(
            &events[2],
            ActivityEvent::Started {
                id,
                parent_id: Some(parent_id),
                kind: ActivityKind::Assistant,
                status: ActivityStatus::Success,
                metadata,
            } if id.as_str() == "task-g1/reasoning/1"
                && parent_id.as_str() == "task-g1"
                && metadata.label == "reasoning summaries ×3"
                && metadata.detail.as_deref() == Some("1. checked inputs\n2. verified output\n3. planned fix")
        ));
    }

    #[test]
    fn subagent_activity_sink_splits_reasoning_groups_on_activity_boundaries() {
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
            reasoning_summary_group_count: 0,
            reasoning_summary_group_lines: Vec::new(),
            progress_reporter: None,
            cancellation: AgentCancellation::default(),
        };

        sink.output_event(OutputEvent::ThinkingSummaryComplete {
            text: "first".to_string(),
        })
        .unwrap();
        sink.output_event(OutputEvent::ToolStarted {
            call: Box::new(ToolCall {
                id: "child_tool".to_string(),
                name: "bash".to_string(),
                arguments: json!({"command":"true","timeout":5}),
            }),
            label: "bash true".to_string(),
        })
        .unwrap();
        sink.output_event(OutputEvent::ThinkingSummaryComplete {
            text: "second\nthird".to_string(),
        })
        .unwrap();
        sink.output_event(OutputEvent::AssistantDelta {
            text: "answer".to_string(),
        })
        .unwrap();
        sink.output_event(OutputEvent::ThinkingSummaryComplete {
            text: "fourth".to_string(),
        })
        .unwrap();

        let events = events.lock().unwrap();
        let reasoning = events
            .iter()
            .filter_map(|event| match event {
                ActivityEvent::Started { id, metadata, .. }
                    if id.as_str().contains("/reasoning/") =>
                {
                    Some((id.as_str().to_string(), metadata.label.clone()))
                }
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(
            reasoning,
            vec![
                (
                    "task-g1/reasoning/1".to_string(),
                    "reasoning summaries ×1".to_string()
                ),
                (
                    "task-g1/reasoning/2".to_string(),
                    "reasoning summaries ×2".to_string()
                ),
                (
                    "task-g1/reasoning/3".to_string(),
                    "reasoning summaries ×1".to_string()
                ),
            ]
        );
    }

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
            reasoning_summary_group_count: 0,
            reasoning_summary_group_lines: Vec::new(),
            progress_reporter: None,
            cancellation: AgentCancellation::default(),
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
                && !preview.contains("TOOL START")
                && preview.contains("Status: failure")
                && preview.contains("Output preview\nstderr: boom")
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
            reasoning_summary_group_count: 0,
            reasoning_summary_group_lines: Vec::new(),
            progress_reporter: None,
            cancellation: AgentCancellation::default(),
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
                && !preview.contains("TOOL START")
                && preview.contains("Status: success")
                && preview.contains("Output preview\napplied 1 edits")
                && preview.contains("Diff preview\ndiff --git a/src/lib.rs b/src/lib.rs")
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

    struct TokenUsageProvider;

    struct LargeOutputProvider;

    impl Provider for LargeOutputProvider {
        fn stream(
            &self,
            _request: ProviderRequest,
            on_event: &mut dyn FnMut(ProviderEvent) -> anyhow::Result<()>,
        ) -> anyhow::Result<()> {
            on_event(ProviderEvent::TextDelta(
                "x".repeat(SUBAGENT_RESULT_OUTPUT_CHAR_LIMIT + 1024),
            ))?;
            on_event(ProviderEvent::Done)?;
            Ok(())
        }
    }

    impl Provider for TokenUsageProvider {
        fn stream(
            &self,
            _request: ProviderRequest,
            on_event: &mut dyn FnMut(ProviderEvent) -> anyhow::Result<()>,
        ) -> anyhow::Result<()> {
            on_event(ProviderEvent::Usage(Usage {
                input: 40,
                output: 2,
                cache_read: 0,
                cache_write: 0,
                total: 123,
                reasoning_tokens: None,
            }))?;
            on_event(ProviderEvent::TextDelta("done".to_string()))?;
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
            provider_override: None,
            parent_tools: ToolRuntime::new(cwd).unwrap(),
            parent_cwd: cwd.to_path_buf(),
            cancellation: AgentCancellation::default(),
            profiles: BTreeMap::new(),
            subagent_profiles_prompt: None,
            sessions_root: None,
            depth: 0,
            parent_activity_id: None,
            activity_sender: None,
            inherited_hooks: None,
        }
    }

    fn completed_result(id: &str, total_tokens: Option<u64>) -> SubagentTaskResult {
        SubagentTaskResult {
            id: id.to_string(),
            status: SubagentStatus::Completed,
            intent: format!("intent {id}"),
            agent: None,
            identity: None,
            cwd: PathBuf::from("."),
            session_id: None,
            session_path: None,
            total_tokens,
            changed_files: Vec::new(),
            output: "done".to_string(),
            output_truncated: false,
            error: None,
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

    struct PolicyToolProvider {
        requests: Mutex<Vec<ProviderRequest>>,
    }

    impl PolicyToolProvider {
        fn new() -> Self {
            Self {
                requests: Mutex::new(Vec::new()),
            }
        }
    }

    impl Provider for PolicyToolProvider {
        fn stream(
            &self,
            request: ProviderRequest,
            on_event: &mut dyn FnMut(ProviderEvent) -> anyhow::Result<()>,
        ) -> anyhow::Result<()> {
            let has_tool_result = !request.tool_results().is_empty();
            self.requests.lock().unwrap().push(request);
            if has_tool_result {
                on_event(ProviderEvent::TextDelta("child done".to_string()))?;
            } else {
                on_event(ProviderEvent::ToolCall(ToolCall {
                    id: "write_policy_1".to_string(),
                    name: "write".to_string(),
                    arguments: json!({"path":"policy.txt","content":"target ran"}),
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
            model: None,
            reasoning: None,
            path: PathBuf::from(format!("{id}.md")),
            prompt: prompt.to_string(),
        }
    }

    #[test]
    fn run_parallel_subagents_caps_large_child_output_in_result() {
        let temp = tempfile::TempDir::new().unwrap();
        let output = run_parallel_subagents(
            ParallelSubagentsArgs {
                concurrency: Some(1),
                tasks: vec![SubagentTask {
                    intent: "large child output".into(),
                    agent: None,
                    identity: None,
                    context: None,
                    cwd: None,
                }],
            },
            config(Arc::new(LargeOutputProvider), temp.path()),
        )
        .unwrap();

        let result = &output.results[0];
        assert_eq!(result.status, SubagentStatus::Completed);
        assert!(result.output_truncated);
        assert!(result.output.chars().count() <= SUBAGENT_RESULT_OUTPUT_CHAR_LIMIT);
        assert!(
            result
                .output
                .contains(SUBAGENT_TRUNCATION_MARKER.trim_start())
        );
    }

    #[test]
    fn child_agent_inherits_configured_markdown_before_identity_prompt() {
        let temp = tempfile::TempDir::new().unwrap();
        let instructions = vec![
            InstructionFile {
                kind: InstructionSourceKind::Repository,
                path: PathBuf::from("/repo/AGENTS.md"),
                content: "repo rules".to_string(),
            },
            InstructionFile {
                kind: InstructionSourceKind::Configured,
                path: PathBuf::from("/shared/team.md"),
                content: "configured shared rules".to_string(),
            },
        ];
        let mut config = config(Arc::new(CountingProvider::new("never")), temp.path());
        config.parent_agent = AgentSession::new(
            "model",
            &instructions,
            &crate::skills::SkillDiscovery::default(),
        );
        config.profiles.insert(
            "reviewer".to_string(),
            profile("reviewer", "IDENTITY REVIEWER BODY"),
        );
        let task = SubagentTask {
            intent: "inspect".to_string(),
            agent: None,
            identity: Some("reviewer".to_string()),
            context: None,
            cwd: None,
        };

        let child = child_agent_for_task(&task, temp.path(), &config).unwrap();
        let prompt = child.agent.system_prompt();

        let repo_index = prompt.find("repo rules").unwrap();
        let configured_index = prompt.find("configured shared rules").unwrap();
        let identity_index = prompt.find("IDENTITY REVIEWER BODY").unwrap();
        assert!(repo_index < configured_index, "{prompt}");
        assert!(configured_index < identity_index, "{prompt}");
        assert!(prompt.contains("/shared/team.md"), "{prompt}");
    }

    struct NestedSubagentsProvider {
        requests: Mutex<Vec<ProviderRequest>>,
        respect_schema_hiding: bool,
    }

    struct ChildCancelingProvider {
        cancel: Arc<AtomicBool>,
        requests: Mutex<Vec<ProviderRequest>>,
    }

    struct StallingAfterToolResultProvider {
        requests: Mutex<Vec<ProviderRequest>>,
        saw_continuation: AtomicBool,
        saw_cancellation: AtomicBool,
        attempted_post_cancel_event: AtomicBool,
        unblock: AtomicBool,
    }

    impl StallingAfterToolResultProvider {
        fn new() -> Self {
            Self {
                requests: Mutex::new(Vec::new()),
                saw_continuation: AtomicBool::new(false),
                saw_cancellation: AtomicBool::new(false),
                attempted_post_cancel_event: AtomicBool::new(false),
                unblock: AtomicBool::new(false),
            }
        }

        fn unblock(&self) {
            self.unblock.store(true, Ordering::SeqCst);
        }
    }

    impl Provider for StallingAfterToolResultProvider {
        fn stream(
            &self,
            request: ProviderRequest,
            on_event: &mut dyn FnMut(ProviderEvent) -> anyhow::Result<()>,
        ) -> anyhow::Result<()> {
            self.stream_cancellable(request, &AgentCancellation::default(), on_event)
        }

        fn stream_cancellable(
            &self,
            request: ProviderRequest,
            cancellation: &AgentCancellation,
            on_event: &mut dyn FnMut(ProviderEvent) -> anyhow::Result<()>,
        ) -> anyhow::Result<()> {
            let has_tool_result = !request.tool_results().is_empty();
            self.requests.lock().unwrap().push(request);
            if has_tool_result {
                self.saw_continuation.store(true, Ordering::SeqCst);
                while !self.unblock.load(Ordering::SeqCst) {
                    if cancellation.is_canceled() {
                        self.saw_cancellation.store(true, Ordering::SeqCst);
                        self.attempted_post_cancel_event
                            .store(true, Ordering::SeqCst);
                        on_event(ProviderEvent::ToolCall(ToolCall {
                            id: "bash_after_cancel".to_string(),
                            name: "bash".to_string(),
                            arguments: json!({"command":"printf unsafe","timeout":5}),
                        }))?;
                        return Ok(());
                    }
                    thread::sleep(Duration::from_millis(10));
                }
                on_event(ProviderEvent::Done)?;
            } else {
                on_event(ProviderEvent::ToolCall(ToolCall {
                    id: "bash_stall_1".to_string(),
                    name: "bash".to_string(),
                    arguments: json!({"command":"printf 'child bash ok'","timeout":5}),
                }))?;
                on_event(ProviderEvent::Done)?;
            }
            Ok(())
        }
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
                respect_schema_hiding: true,
            }
        }

        fn ignoring_schema_hiding() -> Self {
            Self {
                requests: Mutex::new(Vec::new()),
                respect_schema_hiding: false,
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
            self.requests.lock().unwrap().push(request.clone());
            if self.respect_schema_hiding && !request.parallel_subagents_tool_enabled() {
                on_event(ProviderEvent::TextDelta("schema hidden".to_string()))?;
            } else if has_tool_result {
                on_event(ProviderEvent::TextDelta("nested complete".to_string()))?;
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
    fn parallel_subagents_stalled_child_returns_failed_result_and_preserves_child_tool_result() {
        let temp = tempfile::TempDir::new().unwrap();
        let provider = Arc::new(StallingAfterToolResultProvider::new());
        let events: Arc<Mutex<Vec<ActivityEvent>>> = Arc::new(Mutex::new(Vec::new()));
        let captured = Arc::clone(&events);
        let mut cfg = config(provider.clone(), temp.path());
        cfg.sessions_root = Some(temp.path().join("sessions"));
        cfg.activity_sender = Some(Arc::new(move |event| captured.lock().unwrap().push(event)));

        let output = run_parallel_subagents_with_wait(
            ParallelSubagentsArgs {
                concurrency: Some(1),
                tasks: vec![
                    SubagentTask {
                        intent: "run bash then stall".into(),
                        agent: None,
                        identity: None,
                        context: None,
                        cwd: None,
                    },
                    SubagentTask {
                        intent: "must not start after sibling stall".into(),
                        agent: None,
                        identity: None,
                        context: None,
                        cwd: None,
                    },
                ],
            },
            cfg,
            SchedulerWaitConfig {
                poll_interval: Duration::from_millis(10),
                stall_after: Duration::from_millis(500),
            },
        )
        .unwrap();

        assert_eq!(output.summary.total, 2);
        assert_eq!(output.summary.completed, 0);
        assert_eq!(output.summary.failed, 2);
        let result = &output.results[0];
        assert_eq!(result.status, SubagentStatus::Failed);
        assert!(
            result
                .error
                .as_deref()
                .unwrap()
                .contains("stalled with no activity"),
            "{:?}",
            result.error
        );
        let session_path = result.session_path.as_ref().expect("child session path");
        assert!(session_path.exists());
        assert_eq!(output.results[1].status, SubagentStatus::Failed);
        assert!(output.results[1].session_path.is_none());
        assert!(
            output.results[1]
                .error
                .as_deref()
                .unwrap()
                .contains("did not start before scheduler workers stalled")
        );

        assert!(provider.saw_continuation.load(Ordering::SeqCst));
        let requests = provider.requests.lock().unwrap();
        assert_eq!(requests.len(), 2);
        let continuation_results = requests[1].tool_results();
        assert_eq!(continuation_results.len(), 1);
        assert_eq!(continuation_results[0].call_id, "bash_stall_1");
        assert!(continuation_results[0].success);
        assert!(continuation_results[0].output.contains("child bash ok"));
        drop(requests);

        let session_jsonl = std::fs::read_to_string(session_path).unwrap();
        assert!(session_jsonl.contains("tool_call"), "{session_jsonl}");
        assert!(session_jsonl.contains("tool_result"), "{session_jsonl}");
        assert!(session_jsonl.contains("bash_stall_1"), "{session_jsonl}");
        assert!(session_jsonl.contains("child bash ok"), "{session_jsonl}");
        assert!(
            !session_jsonl.contains("hook_lifecycle"),
            "child subagent tool calls with inherited_hooks=None should not run hooks: {session_jsonl}"
        );

        let events = events.lock().unwrap();
        assert_eq!(
            events
                .iter()
                .filter(|event| matches!(event, ActivityEvent::Finished { id, status: ActivityStatus::Failed, .. } if id.as_str() == "subagents/g1"))
                .count(),
            1
        );
        assert!(events.iter().any(|event| matches!(event, ActivityEvent::FinalPreview { id, status: Some(ActivityStatus::Success), .. } if id.as_str() == "bash_stall_1")));
        assert!(!events.iter().any(|event| matches!(event, ActivityEvent::FinalPreview { id, .. } if id.as_str() == "bash_after_cancel")));
        drop(events);

        let deadline = std::time::Instant::now() + Duration::from_secs(1);
        while !provider.saw_cancellation.load(Ordering::SeqCst)
            && std::time::Instant::now() < deadline
        {
            thread::sleep(Duration::from_millis(10));
        }
        assert!(provider.saw_cancellation.load(Ordering::SeqCst));
        assert!(provider.attempted_post_cancel_event.load(Ordering::SeqCst));
        thread::sleep(Duration::from_millis(100));
        assert_eq!(provider.requests.lock().unwrap().len(), 2);
        let session_jsonl_after_cancel = std::fs::read_to_string(session_path).unwrap();
        assert!(
            !session_jsonl_after_cancel.contains("bash_after_cancel"),
            "{session_jsonl_after_cancel}"
        );
        provider.unblock();
    }

    #[cfg(unix)]
    #[test]
    fn inherited_subagent_hook_payload_uses_child_metadata() {
        let temp = tempfile::TempDir::new().unwrap();
        let provider = Arc::new(WritingProvider::new());
        let mut cfg = config(provider, temp.path());
        cfg.sessions_root = Some(temp.path().join("sessions"));
        cfg.inherited_hooks = Some(
            HookRuntime::new(
                temp.path(),
                HookSettings {
                    enabled: true,
                    before_tool: vec![HookDefinition {
                        label: Some("capture-child".into()),
                        command: "cat > child-hook.json".into(),
                        include_tools: vec!["write".into()],
                        ..HookDefinition::default()
                    }],
                    ..HookSettings::default()
                },
                true,
            )
            .unwrap(),
        );

        let output = run_parallel_subagents(
            ParallelSubagentsArgs {
                concurrency: Some(1),
                tasks: vec![SubagentTask {
                    intent: "write from child".into(),
                    agent: Some("reviewer".into()),
                    identity: None,
                    context: None,
                    cwd: None,
                }],
            },
            cfg,
        )
        .unwrap();

        assert_eq!(output.summary.completed, 1);
        let result = &output.results[0];
        let session_path = result.session_path.as_ref().expect("child session path");
        let payload: serde_json::Value = serde_json::from_str(
            &std::fs::read_to_string(temp.path().join("child-hook.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(payload["context"]["invocation_mode"], "subagent");
        assert_eq!(payload["context"]["subagent"], true);
        assert_eq!(payload["context"]["agent_id"], "reviewer");
        assert_eq!(
            payload["context"]["session_id"],
            result.session_id.as_deref().unwrap()
        );
        assert_eq!(
            payload["context"]["session_path"],
            session_path.display().to_string()
        );
        assert_eq!(payload["context"]["turn_id"], "turn-0");
        assert!(
            payload["context"]["message_id"]
                .as_str()
                .unwrap()
                .contains("write_1")
        );
        assert_eq!(payload["affected_paths"][0]["path"], "child.txt");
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
    fn parallel_subagents_summary_omits_total_tokens_when_any_result_usage_unknown() {
        let output = output_from_results(vec![
            completed_result("g1", Some(100)),
            completed_result("g2", None),
        ]);

        assert_eq!(output.summary.completed, 2);
        assert_eq!(output.summary.failed, 0);
        assert_eq!(output.summary.total_tokens, None);
        assert_eq!(output.results[0].total_tokens, Some(100));
        assert_eq!(output.results[1].total_tokens, None);
    }

    #[test]
    fn parallel_subagents_summary_sums_total_tokens_when_all_results_known() {
        let output = output_from_results(vec![
            completed_result("g1", Some(100)),
            completed_result("g2", Some(23)),
        ]);

        assert_eq!(output.summary.completed, 2);
        assert_eq!(output.summary.failed, 0);
        assert_eq!(output.summary.total_tokens, Some(123));
    }

    #[test]
    fn parallel_subagents_output_includes_total_tokens_when_provider_reports_usage() {
        let temp = tempfile::TempDir::new().unwrap();
        let provider = Arc::new(TokenUsageProvider);
        let output = run_parallel_subagents(
            ParallelSubagentsArgs {
                concurrency: Some(2),
                tasks: vec![
                    SubagentTask {
                        intent: "first".into(),
                        agent: None,
                        identity: None,
                        context: None,
                        cwd: None,
                    },
                    SubagentTask {
                        intent: "second".into(),
                        agent: None,
                        identity: None,
                        context: None,
                        cwd: None,
                    },
                ],
            },
            config(provider, temp.path()),
        )
        .unwrap();

        assert_eq!(output.summary.completed, 2);
        assert_eq!(output.summary.total_tokens, Some(246));
        assert_eq!(output.results[0].total_tokens, Some(123));
        assert_eq!(output.results[1].total_tokens, Some(123));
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

        assert!(crate::agent::cancellation::is_run_canceled(&error));
        assert_eq!(provider.requests.lock().unwrap().len(), 1);
    }

    #[test]
    fn scheduler_mutex_poisoning_returns_errors() {
        let (cancellation, cancel_handle) = AgentCancellation::default().child_token();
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
            cancellation,
            cancel_handle,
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
            provider_override: None,
            parent_tools: ToolRuntime::new(temp.path()).unwrap(),
            parent_cwd: temp.path().to_path_buf(),
            cancellation: AgentCancellation::default(),
            profiles: BTreeMap::new(),
            subagent_profiles_prompt: None,
            sessions_root: None,
            depth: 0,
            parent_activity_id: None,
            activity_sender: None,
            inherited_hooks: None,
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
    fn subagent_with_parallel_tool_receives_available_identity_list() {
        let temp = tempfile::TempDir::new().unwrap();
        let provider = Arc::new(CountingProvider::new("never"));
        let mut cfg = config(provider.clone(), temp.path());
        cfg.profiles.insert(
            "frontend-dev".to_string(),
            profile("frontend-dev", "PROFILE BODY MUST NOT LEAK IN LIST"),
        );
        cfg.subagent_profiles_prompt = Some(
            "<Subagent-Identities>\n- `frontend-dev` — UI work\n</Subagent-Identities>".to_string(),
        );

        run_parallel_subagents(
            ParallelSubagentsArgs {
                concurrency: Some(1),
                tasks: vec![SubagentTask {
                    intent: "inspect available identities".into(),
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
        assert!(system.contains("<Subagent-Identities>"), "{system}");
        assert!(system.contains("`frontend-dev` — UI work"), "{system}");
        assert!(
            !system.contains("PROFILE BODY MUST NOT LEAK IN LIST"),
            "{system}"
        );
    }

    #[test]
    fn subagent_at_parallel_tool_depth_limit_does_not_receive_identity_list() {
        let temp = tempfile::TempDir::new().unwrap();
        let provider = Arc::new(CountingProvider::new("never"));
        let mut cfg = config(provider.clone(), temp.path());
        cfg.parent_tools = ToolRuntime::new_with_settings(
            temp.path(),
            crate::tools::ToolSettings {
                parallel_subagents: crate::tools::ParallelSubagentsToolSettings {
                    max_depth: 2,
                    ..crate::tools::ParallelSubagentsToolSettings::default()
                },
                ..crate::tools::ToolSettings::default()
            },
        )
        .unwrap();
        cfg.depth = 1;
        cfg.profiles.insert(
            "frontend-dev".to_string(),
            profile("frontend-dev", "PROFILE BODY"),
        );
        cfg.subagent_profiles_prompt = Some(
            "<Subagent-Identities>\n- `frontend-dev` — UI work\n</Subagent-Identities>".to_string(),
        );

        run_parallel_subagents(
            ParallelSubagentsArgs {
                concurrency: Some(1),
                tasks: vec![SubagentTask {
                    intent: "at max depth".into(),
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
        assert!(!system.contains("<Subagent-Identities>"), "{system}");
        assert!(!requests[0].parallel_subagents_tool_enabled());
    }

    #[test]
    fn selected_identity_receives_profile_prompt_and_available_identity_list() {
        let temp = tempfile::TempDir::new().unwrap();
        let provider = Arc::new(CountingProvider::new("never"));
        let mut cfg = config(provider.clone(), temp.path());
        cfg.profiles.insert(
            "frontend-dev".to_string(),
            profile("frontend-dev", "PROFILE BODY ONLY FOR FRONTEND"),
        );
        cfg.subagent_profiles_prompt = Some(
            "<Subagent-Identities>\n- `frontend-dev` — UI work\n</Subagent-Identities>".to_string(),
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
        assert!(
            system.contains("PROFILE BODY ONLY FOR FRONTEND"),
            "{system}"
        );
        assert!(system.contains("<Subagent-Identities>"), "{system}");
        assert!(system.contains("`frontend-dev` — UI work"), "{system}");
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
    fn selected_identity_model_and_reasoning_override_route_child_provider_request() {
        let temp = tempfile::TempDir::new().unwrap();
        let paths = crate::config::McPaths::from_root(temp.path().join("mc"));
        let mut settings = crate::config::Settings::default();
        settings.custom_providers.insert(
            "local-ai".to_string(),
            crate::config::CustomProviderConfig {
                label: "Local AI".to_string(),
                base_url: "http://localhost:8080/v1".to_string(),
                api_key_env_var: None,
                models_dev_provider: None,
                use_responses_endpoint: false,
            },
        );
        crate::config::write_settings(&paths, &settings).unwrap();
        let mut entry = crate::model_catalog::ModelCatalogEntry::new("local-ai", "gpt-test");
        entry.supports_reasoning_effort = Some(true);
        crate::model_catalog::write_catalog_cache_for_configured_provider(
            &paths,
            "local-ai",
            &[entry],
        )
        .unwrap();
        let parent_provider = Arc::new(CountingProvider::new("never"));
        let override_provider = Arc::new(CountingProvider::new("never"));
        let resolver_provider = override_provider.clone();
        let expected_cwd = temp.path().canonicalize().unwrap();
        let mut cfg = config(parent_provider.clone(), temp.path());
        cfg.provider_override = Some(SubagentProviderOverride::new(
            paths,
            Arc::new(move |selection, cwd| {
                assert_eq!(cwd.canonicalize().unwrap(), expected_cwd);
                assert_eq!(selection.provider, "local-ai");
                assert_eq!(selection.model, "gpt-test");
                let provider: Arc<dyn Provider> = resolver_provider.clone();
                Ok(provider)
            }),
        ));
        let mut frontend = profile("frontend-dev", "PROFILE BODY ONLY FOR FRONTEND");
        frontend.model = Some(profiles::SubagentModelOverride {
            provider: "local-ai".to_string(),
            model: "gpt-test".to_string(),
        });
        frontend.reasoning = Some(crate::thinking::ThinkingLevel::High);
        cfg.profiles.insert("frontend-dev".to_string(), frontend);

        let output = run_parallel_subagents(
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

        assert_eq!(output.results[0].status, SubagentStatus::Completed);
        assert!(parent_provider.requests.lock().unwrap().is_empty());
        let requests = override_provider.requests.lock().unwrap();
        assert_eq!(requests.len(), 1);
        let request = &requests[0];
        assert_eq!(request.model, "gpt-test");
        assert_eq!(request.thinking_level, crate::thinking::ThinkingLevel::High);
        assert!(request.explicit_reasoning_supported());
        assert!(
            request.messages()[0]
                .content
                .contains("PROFILE BODY ONLY FOR FRONTEND")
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
        let main_agent = crate::agent::runner::append_primary_agent_to_main_prompt(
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
    fn dispatch_truncates_large_result_fields_without_changing_json_schema() {
        let mut output = ParallelSubagentsOutput {
            summary: ParallelSubagentsSummary {
                total: 2,
                completed: 1,
                failed: 1,
                total_tokens: None,
            },
            results: vec![
                SubagentTaskResult {
                    id: "g1".to_string(),
                    status: SubagentStatus::Completed,
                    intent: "large output".to_string(),
                    agent: None,
                    identity: None,
                    cwd: PathBuf::from("/tmp"),
                    session_id: Some("child-session-1".to_string()),
                    session_path: Some(PathBuf::from("/tmp/subagents/child-session-1.jsonl")),
                    total_tokens: None,
                    changed_files: vec![PathBuf::from("src/lib.rs")],
                    output: "x".repeat(SUBAGENT_RESULT_OUTPUT_CHAR_LIMIT + 100),
                    output_truncated: false,
                    error: None,
                },
                SubagentTaskResult {
                    id: "g2".to_string(),
                    status: SubagentStatus::Failed,
                    intent: "large error".to_string(),
                    agent: None,
                    identity: None,
                    cwd: PathBuf::from("/tmp"),
                    session_id: Some("child-session-2".to_string()),
                    session_path: Some(PathBuf::from("/tmp/subagents/child-session-2.jsonl")),
                    total_tokens: None,
                    changed_files: vec![PathBuf::from("src/main.rs")],
                    output: String::new(),
                    output_truncated: false,
                    error: Some("e".repeat(SUBAGENT_RESULT_ERROR_CHAR_LIMIT + 100)),
                },
            ],
        };

        truncate_parallel_subagents_output(&mut output);
        let json = serde_json::to_string_pretty(&output).unwrap();
        let value: Value = serde_json::from_str(&json).unwrap();

        assert_eq!(value["summary"]["total"], 2);
        assert_eq!(value["results"].as_array().unwrap().len(), 2);
        assert_eq!(value["results"][0]["id"], "g1");
        assert_eq!(value["results"][0]["status"], "completed");
        assert_eq!(
            value["results"][0]["session_path"],
            "/tmp/subagents/child-session-1.jsonl"
        );
        assert_eq!(value["results"][0]["changed_files"][0], "src/lib.rs");
        assert_eq!(value["results"][0]["output_truncated"], true);
        assert!(value["results"][0]["error"].is_null());
        assert!(
            value["results"][0]["output"]
                .as_str()
                .unwrap()
                .contains(SUBAGENT_TRUNCATION_MARKER.trim_start())
        );
        assert_eq!(value["results"][1]["id"], "g2");
        assert_eq!(value["results"][1]["status"], "failed");
        assert_eq!(
            value["results"][1]["session_path"],
            "/tmp/subagents/child-session-2.jsonl"
        );
        assert_eq!(value["results"][1]["changed_files"][0], "src/main.rs");
        assert_eq!(value["results"][1]["output_truncated"], true);
        assert!(
            value["results"][1]["error"]
                .as_str()
                .unwrap()
                .contains(SUBAGENT_TRUNCATION_MARKER.trim_start())
        );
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
            config(provider.clone(), temp.path()),
        )
        .unwrap();

        let changed_file = temp.path().join("child.txt").canonicalize().unwrap();
        assert_eq!(
            std::fs::read_to_string(&changed_file).unwrap(),
            "made by child"
        );
        assert_eq!(output.results[0].changed_files, vec![changed_file]);
        let requests = provider.requests.lock().unwrap();
        assert_eq!(requests.len(), 2);
        assert!(
            requests
                .iter()
                .all(|request| request.semantic_progress_timeout()
                    == Some(SUBAGENT_PROVIDER_STREAM_NO_SEMANTIC_PROGRESS_TIMEOUT))
        );
    }

    #[cfg(unix)]
    #[test]
    fn inherited_hooks_run_child_write_with_child_cwd_and_session_only() {
        let temp = tempfile::TempDir::new().unwrap();
        let child_dir = temp.path().join("child");
        std::fs::create_dir(&child_dir).unwrap();
        let provider = Arc::new(WritingProvider::new());
        let runtime = HookRuntime::new(
            temp.path(),
            HookSettings {
                enabled: true,
                before_tool: vec![HookDefinition {
                    label: Some("child-cwd-capture".into()),
                    command: "cat > hook-payload.json".into(),
                    include_tools: vec!["write".into()],
                    ..HookDefinition::default()
                }],
                ..HookSettings::default()
            },
            true,
        )
        .unwrap();
        let mut cfg = config(provider, temp.path());
        cfg.sessions_root = Some(temp.path().join("sessions"));
        cfg.inherited_hooks = Some(runtime);

        let output = run_parallel_subagents(
            ParallelSubagentsArgs {
                concurrency: Some(1),
                tasks: vec![SubagentTask {
                    intent: "write child file".into(),
                    agent: None,
                    identity: None,
                    context: None,
                    cwd: Some(PathBuf::from("child")),
                }],
            },
            cfg,
        )
        .unwrap();

        assert_eq!(output.summary.failed, 0);
        assert!(!temp.path().join("hook-payload.json").exists());
        let payload_text = std::fs::read_to_string(child_dir.join("hook-payload.json")).unwrap();
        let payload: Value = serde_json::from_str(&payload_text).unwrap();
        let expected_child_cwd = child_dir.canonicalize().unwrap().display().to_string();
        assert_eq!(payload["cwd"].as_str(), Some(expected_child_cwd.as_str()));
        assert_eq!(
            payload["context"]["cwd"].as_str(),
            Some(expected_child_cwd.as_str())
        );
        assert_eq!(payload["context"]["invocation_mode"], "subagent");
        assert_eq!(payload["context"]["subagent"], true);
        assert!(payload["context"]["session_id"].as_str().is_some());
        let session_path = payload["context"]["session_path"].as_str().unwrap();
        assert!(
            session_path.contains("/sessions/subagents/"),
            "{session_path}"
        );
        assert!(session_path.ends_with(".jsonl"), "{session_path}");
        let session_jsonl =
            std::fs::read_to_string(output.results[0].session_path.as_ref().unwrap()).unwrap();
        assert!(session_jsonl.contains("hook_lifecycle"), "{session_jsonl}");
        assert!(
            session_jsonl.contains("child-cwd-capture"),
            "{session_jsonl}"
        );
        let parent_result_content = serde_json::to_string(&output).unwrap();
        assert!(!parent_result_content.contains("hook_lifecycle"));
        assert!(!parent_result_content.contains("child-cwd-capture"));
    }

    #[cfg(unix)]
    #[test]
    fn absent_inherited_hooks_leave_child_session_without_hook_records() {
        let temp = tempfile::TempDir::new().unwrap();
        let provider = Arc::new(WritingProvider::new());
        let mut cfg = config(provider, temp.path());
        cfg.sessions_root = Some(temp.path().join("sessions"));
        cfg.inherited_hooks = None;

        let output = run_parallel_subagents(
            ParallelSubagentsArgs {
                concurrency: Some(1),
                tasks: vec![SubagentTask {
                    intent: "write child file".into(),
                    agent: None,
                    identity: None,
                    context: None,
                    cwd: None,
                }],
            },
            cfg,
        )
        .unwrap();

        let session_jsonl =
            std::fs::read_to_string(output.results[0].session_path.as_ref().unwrap()).unwrap();
        assert!(!session_jsonl.contains("hook_lifecycle"), "{session_jsonl}");
        assert!(
            !session_jsonl.contains("hook_diagnostic"),
            "{session_jsonl}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn inherited_hook_failure_policies_preserve_local_records_and_parent_safety() {
        for (policy, target_runs, failed) in [
            (HookFailurePolicy::Ignore, true, false),
            (HookFailurePolicy::Warn, true, false),
            (HookFailurePolicy::Block, false, false),
            (HookFailurePolicy::Fail, false, true),
        ] {
            let temp = tempfile::TempDir::new().unwrap();
            let provider = Arc::new(PolicyToolProvider::new());
            let runtime = HookRuntime::new(
                temp.path(),
                HookSettings {
                    enabled: true,
                    before_tool: vec![HookDefinition {
                        label: Some("CHILD_HOOK_LABEL_LEAK_MARKER".into()),
                        command:
                            "printf CHILD_STDOUT_POISON; printf CHILD_STDERR_POISON >&2; exit 7"
                                .into(),
                        failure_policy: Some(policy),
                        include_tools: vec!["write".into()],
                        ..HookDefinition::default()
                    }],
                    ..HookSettings::default()
                },
                true,
            )
            .unwrap();
            let mut cfg = config(provider.clone(), temp.path());
            cfg.sessions_root = Some(temp.path().join("sessions"));
            cfg.inherited_hooks = Some(runtime);

            let output = run_parallel_subagents(
                ParallelSubagentsArgs {
                    concurrency: Some(1),
                    tasks: vec![SubagentTask {
                        intent: format!("policy {}", policy.as_str()),
                        agent: None,
                        identity: None,
                        context: None,
                        cwd: None,
                    }],
                },
                cfg,
            )
            .unwrap();

            assert_eq!(
                output.results[0].status == SubagentStatus::Failed,
                failed,
                "{policy:?}"
            );
            assert_eq!(
                temp.path().join("policy.txt").exists(),
                target_runs,
                "{policy:?}"
            );
            let session_jsonl =
                std::fs::read_to_string(output.results[0].session_path.as_ref().unwrap()).unwrap();
            assert!(
                session_jsonl.contains("hook_lifecycle"),
                "{policy:?}: {session_jsonl}"
            );
            assert!(
                session_jsonl.contains("CHILD_HOOK_LABEL_LEAK_MARKER"),
                "{policy:?}: {session_jsonl}"
            );
            if matches!(
                policy,
                HookFailurePolicy::Warn | HookFailurePolicy::Block | HookFailurePolicy::Fail
            ) {
                assert!(
                    session_jsonl.contains("hook_diagnostic"),
                    "{policy:?}: {session_jsonl}"
                );
            }
            let parent_result_content = serde_json::to_string(&output).unwrap();
            for marker in [
                "CHILD_HOOK_LABEL_LEAK_MARKER",
                "CHILD_STDOUT_POISON",
                "CHILD_STDERR_POISON",
                "hook_lifecycle",
                "hook_diagnostic",
            ] {
                assert!(
                    !parent_result_content.contains(marker),
                    "{policy:?}: marker {marker} leaked in {parent_result_content}"
                );
            }
            if policy == HookFailurePolicy::Fail {
                assert_eq!(
                    output.results[0].error.as_deref(),
                    Some(
                        "child subagent stopped by local hook policy; inspect child session JSONL for local hook details"
                    )
                );
            }
        }
    }

    #[cfg(unix)]
    #[test]
    fn inherited_hook_activity_is_local_only_and_respects_visibility_setting() {
        for show_in_tui in [true, false] {
            let temp = tempfile::TempDir::new().unwrap();
            let provider = Arc::new(WritingProvider::new());
            let events: Arc<Mutex<Vec<ActivityEvent>>> = Arc::new(Mutex::new(Vec::new()));
            let captured = Arc::clone(&events);
            let runtime = HookRuntime::new(
                temp.path(),
                HookSettings {
                    enabled: true,
                    show_in_tui,
                    before_tool: vec![HookDefinition {
                        label: Some("CHILD_TUI_HOOK_MARKER".into()),
                        command: "true".into(),
                        include_tools: vec!["write".into()],
                        ..HookDefinition::default()
                    }],
                    ..HookSettings::default()
                },
                true,
            )
            .unwrap();
            let mut cfg = config(provider, temp.path());
            cfg.sessions_root = Some(temp.path().join("sessions"));
            cfg.inherited_hooks = Some(runtime);
            cfg.activity_sender = Some(Arc::new(move |event| captured.lock().unwrap().push(event)));

            let output = run_parallel_subagents(
                ParallelSubagentsArgs {
                    concurrency: Some(1),
                    tasks: vec![SubagentTask {
                        intent: "visible hook activity".into(),
                        agent: None,
                        identity: None,
                        context: None,
                        cwd: None,
                    }],
                },
                cfg,
            )
            .unwrap();

            let session_jsonl =
                std::fs::read_to_string(output.results[0].session_path.as_ref().unwrap()).unwrap();
            assert!(session_jsonl.contains("hook_lifecycle"));
            let has_hook_activity = events.lock().unwrap().iter().any(|event| {
                matches!(
                    event,
                    ActivityEvent::Started {
                        kind: ActivityKind::Hook,
                        ..
                    }
                )
            });
            assert_eq!(has_hook_activity, show_in_tui);
            let parent_result_content = serde_json::to_string(&output).unwrap();
            assert!(!parent_result_content.contains("CHILD_TUI_HOOK_MARKER"));
            assert!(!parent_result_content.contains("hook_lifecycle"));
        }
    }

    #[test]
    fn subagent_task_activity_metadata_includes_prompt_detail() {
        let task = SubagentTask {
            intent: "inspect parent detail payload".into(),
            agent: Some("issue-43-plan".into()),
            identity: Some("frontend-dev".into()),
            context: Some("first context line\nsecond context line".into()),
            cwd: None,
        };

        let metadata = subagent_task_activity_metadata("g1", &task, 2);
        let expected_prompt = subagent_prompt("g1", &task);

        assert_eq!(
            metadata.label,
            "g1 · depth 2 · inspect parent detail payload"
        );
        assert_eq!(
            metadata.fields,
            vec![
                ("depth".to_string(), "2".to_string()),
                ("identity".to_string(), "frontend-dev".to_string()),
                ("agent".to_string(), "issue-43-plan".to_string()),
            ]
        );
        assert_eq!(metadata.detail.as_deref(), Some(expected_prompt.as_str()));
        assert!(
            expected_prompt.contains("Subagent g1 task intent:\ninspect parent detail payload")
        );
        assert!(expected_prompt.contains("Agent label/persona: issue-43-plan"));
        assert!(expected_prompt.contains("Task context:\nfirst context line\nsecond context line"));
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
        assert_eq!(task_metadata.label, "g1 · depth 1 · one");
        assert_eq!(
            task_metadata.fields,
            vec![
                ("depth".to_string(), "1".to_string()),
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
        let provider = Arc::new(NestedSubagentsProvider::ignoring_schema_hiding());
        let mut cfg = config(provider.clone(), temp.path());
        cfg.parent_tools = ToolRuntime::new_with_settings(
            temp.path(),
            crate::tools::ToolSettings {
                parallel_subagents: crate::tools::ParallelSubagentsToolSettings {
                    max_depth: 1,
                    ..crate::tools::ParallelSubagentsToolSettings::default()
                },
                ..crate::tools::ToolSettings::default()
            },
        )
        .unwrap();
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
            cfg,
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
    fn default_max_depth_allows_one_nested_batch_and_hides_schema_at_limit() {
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
        assert!(
            requests
                .iter()
                .any(ProviderRequest::parallel_subagents_tool_enabled),
            "child request before max depth should expose parallel_subagents"
        );
        assert!(
            requests
                .iter()
                .any(|request| !request.parallel_subagents_tool_enabled()),
            "grandchild request at max depth should hide parallel_subagents"
        );
        let all_tool_results = requests
            .iter()
            .flat_map(|request| request.tool_results())
            .collect::<Vec<_>>();
        assert!(all_tool_results.iter().any(|result| {
            result.call_id == "nested_1"
                && result.success
                && result.output.contains("schema hidden")
        }));
    }

    #[test]
    fn nested_child_at_parallel_tool_depth_limit_does_not_inherit_identity_list() {
        let temp = tempfile::TempDir::new().unwrap();
        let provider = Arc::new(NestedSubagentsProvider::new());
        let mut cfg = config(provider.clone(), temp.path());
        cfg.subagent_profiles_prompt = Some(
            "<Subagent-Identities>\n- `frontend-dev` — UI work\n</Subagent-Identities>".to_string(),
        );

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
            cfg,
        )
        .unwrap();

        assert_eq!(output.summary.completed, 1);
        let requests = provider.requests.lock().unwrap();
        let enabled_systems = requests
            .iter()
            .filter(|request| request.parallel_subagents_tool_enabled())
            .map(|request| request.messages()[0].content.clone())
            .collect::<Vec<_>>();
        assert!(!enabled_systems.is_empty());
        assert!(
            enabled_systems
                .iter()
                .all(|system| system.contains("<Subagent-Identities>")),
            "{enabled_systems:?}"
        );
        let disabled_systems = requests
            .iter()
            .filter(|request| !request.parallel_subagents_tool_enabled())
            .map(|request| request.messages()[0].content.clone())
            .collect::<Vec<_>>();
        assert!(!disabled_systems.is_empty());
        assert!(
            disabled_systems
                .iter()
                .all(|system| !system.contains("<Subagent-Identities>")),
            "{disabled_systems:?}"
        );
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
        cfg.depth = cfg.parent_tools.parallel_subagents_max_depth();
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
