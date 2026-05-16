use serde::Deserialize;
use std::time::Duration;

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
pub(crate) struct ParallelSubagentsArgs {
    pub(crate) tasks: Vec<ParallelSubagentTaskArgs>,
    pub(crate) concurrency: Option<usize>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ParallelSubagentTaskArgs {
    pub(crate) intent: String,
    pub(crate) agent: Option<String>,
    pub(crate) context: Option<String>,
    pub(crate) cwd: Option<String>,
}

impl ParallelSubagentsArgs {
    pub(crate) fn validate(&self) -> anyhow::Result<()> {
        if self.tasks.len() > 10 {
            anyhow::bail!("tasks must contain at most 10 items");
        }
        for (index, task) in self.tasks.iter().enumerate() {
            if task.intent.trim().is_empty() {
                anyhow::bail!("task {index} intent must not be empty");
            }
            let _ = (&task.agent, &task.context, &task.cwd);
        }
        if let Some(concurrency) = self.concurrency {
            if !(1..=4).contains(&concurrency) {
                anyhow::bail!("concurrency must be between 1 and 4");
            }
        }
        Ok(())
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
