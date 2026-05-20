use crate::subagents::{profiles::validate_subagent_identity_id, SubagentTask};
use serde::Deserialize;
use std::{path::PathBuf, time::Duration};

pub(crate) const BASH_STDOUT_MAX_BYTES: usize = 64 * 1024;
pub(crate) const BASH_STDERR_MAX_BYTES: usize = 16 * 1024;
pub(crate) const FILE_READ_MAX_BYTES: u64 = 1024 * 1024;
pub(crate) const FILE_READ_MAX_LINES: usize = 2_000;
pub(crate) const FILE_WRITE_MAX_BYTES: usize = 1024 * 1024;
pub(crate) const FILE_EDIT_TARGET_MAX_BYTES: u64 = 1024 * 1024;
pub(crate) const FILE_EDIT_TEXT_MAX_BYTES: usize = 256 * 1024;
pub(crate) const FILE_EDIT_MAX_COUNT: usize = 64;

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ReadArgs {
    pub(crate) path: String,
    pub(crate) offset: Option<usize>,
    pub(crate) limit: Option<usize>,
}

impl ReadArgs {
    pub(crate) fn validate(self) -> anyhow::Result<Self> {
        if self.offset == Some(0) {
            anyhow::bail!("offset must be at least 1");
        }
        if self.limit == Some(0) {
            anyhow::bail!("limit must be at least 1");
        }
        if self.limit.is_some_and(|limit| limit > FILE_READ_MAX_LINES) {
            anyhow::bail!("limit must be at most {FILE_READ_MAX_LINES} lines");
        }
        Ok(self)
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct BashArgs {
    pub(crate) command: Option<String>,
    pub(crate) cmd: Option<String>,
    pub(crate) timeout: Option<u64>,
}

impl BashArgs {
    pub(crate) fn effective_command(&self) -> Option<&str> {
        self.command.as_deref().or(self.cmd.as_deref())
    }

    pub(crate) fn validate(&self) -> anyhow::Result<()> {
        let command = self
            .effective_command()
            .ok_or_else(|| anyhow::anyhow!("missing command"))?;
        if command.trim().is_empty() {
            anyhow::bail!("command must not be empty");
        }
        if let Some(timeout) = self.timeout {
            if !(1..=300).contains(&timeout) {
                anyhow::bail!("timeout must be between 1 and 300 seconds");
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct WriteArgs {
    pub(crate) path: String,
    pub(crate) content: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct EditArgs {
    pub(crate) path: String,
    pub(crate) edits: Vec<TextEdit>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct TextEdit {
    #[serde(rename = "oldText")]
    pub(crate) old_text: String,
    #[serde(rename = "newText")]
    pub(crate) new_text: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct FfgrepArgs {
    pub(crate) pattern: String,
    pub(crate) path: Option<String>,
    pub(crate) limit: Option<usize>,
    pub(crate) context: Option<usize>,
}

impl FfgrepArgs {
    pub(crate) fn validate(self) -> anyhow::Result<Self> {
        if self.limit == Some(0) {
            anyhow::bail!("limit must be at least 1");
        }
        Ok(self)
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SkillArgs {
    pub(crate) name: String,
    pub(crate) reference: Option<String>,
}

impl SkillArgs {
    pub(crate) fn validate(self) -> anyhow::Result<Self> {
        if self.name.trim().is_empty() {
            anyhow::bail!("skill name must not be empty");
        }
        if let Some(reference) = self.reference.as_deref() {
            if reference.trim().is_empty() {
                anyhow::bail!("reference must not be empty");
            }
            if PathBuf::from(reference).is_absolute() {
                anyhow::bail!("reference path must be relative to the selected skill directory");
            }
        }
        Ok(self)
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ParallelSubagentsArgs {
    pub(crate) tasks: Vec<ParallelSubagentTaskArgs>,
    pub(crate) concurrency: Option<usize>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ParallelSubagentTaskArgs {
    pub(crate) intent: String,
    pub(crate) agent: Option<String>,
    pub(crate) identity: Option<String>,
    pub(crate) context: Option<String>,
    pub(crate) cwd: Option<String>,
}

impl TryFrom<ParallelSubagentsArgs> for crate::subagents::ParallelSubagentsArgs {
    type Error = anyhow::Error;

    fn try_from(args: ParallelSubagentsArgs) -> anyhow::Result<Self> {
        let tasks = args
            .tasks
            .into_iter()
            .map(|task| {
                if let Some(identity) = task.identity.as_deref() {
                    validate_subagent_identity_id(identity)?;
                }
                Ok(SubagentTask {
                    intent: task.intent,
                    agent: task.agent,
                    identity: task.identity,
                    context: task.context,
                    cwd: task.cwd.map(PathBuf::from),
                })
            })
            .collect::<anyhow::Result<Vec<_>>>()?;
        Self::from_validated_parts(tasks, args.concurrency)
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct FfgrepFallbackLimits {
    pub(crate) max_elapsed: Duration,
    pub(crate) max_files: usize,
    pub(crate) max_bytes: u64,
}

pub(crate) const DEFAULT_FFGREP_FALLBACK_LIMITS: FfgrepFallbackLimits = FfgrepFallbackLimits {
    max_elapsed: Duration::from_secs(5),
    max_files: 10_000,
    max_bytes: 64 * 1024 * 1024,
};
