pub(super) mod activity;
pub(super) mod config;
pub(super) mod cwd;
pub(super) mod dto;
pub(crate) mod profiles;
pub(super) mod scheduler;
pub(super) mod worker;

#[cfg(test)]
mod tests;

pub(crate) use config::SubagentProviderOverride;
pub use config::SubagentRunConfig;
#[allow(unused_imports)]
pub(crate) use dto::{
    DEFAULT_SUBAGENT_CONCURRENCY, DEFAULT_SUBAGENT_MAX_DEPTH, MAX_SUBAGENT_CONCURRENCY,
    MAX_SUBAGENT_MAX_DEPTH, MAX_SUBAGENT_TASKS, ParallelSubagentsArgs, ParallelSubagentsOutput,
    ParallelSubagentsSummary, SubagentStatus, SubagentTask, SubagentTaskResult,
};

use crate::{
    output::{ActivityEvent, ActivityId, ActivityKind, ActivityMetadata, ActivityStatus},
    tools::{
        ToolResult, ToolResultDisplay,
        contract::{metadata_key as meta, tool_name},
    },
};
use activity::emit_activity;
use scheduler::{SchedulerWaitConfig, SubagentScheduler};
use serde_json::{Value, json};

pub fn dispatch_parallel_subagents(arguments: Value, config: SubagentRunConfig) -> ToolResult {
    match serde_json::from_value::<ParallelSubagentsArgs>(arguments)
        .map_err(anyhow::Error::from)
        .and_then(|args| run_parallel_subagents(args, config))
    {
        Ok(mut output) => {
            worker::truncate_parallel_subagents_output(&mut output);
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
