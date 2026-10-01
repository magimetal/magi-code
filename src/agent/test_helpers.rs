use super::{
    AgentSession, InstructionFile, Path, SkillDiscovery, ToolRuntime, tool_request_configuration,
};
use std::collections::HashSet;

// Retained for crate-internal compatibility tests around text-delta callbacks;
// normal CLI/TUI paths use `AgentOutputSink`.
pub type AssistantTextSink<'a> = dyn FnMut(&str) -> anyhow::Result<()> + 'a;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(super) struct DeterministicProjectionMetrics {
    pub(super) delta_projections: usize,
    pub(super) projected_items: usize,
}

pub(super) fn advertised_tool_names_for_request(tools: Option<&ToolRuntime>) -> HashSet<String> {
    tool_request_configuration(tools).advertised_tool_names
}

impl AgentSession {
    pub fn new(
        model: impl Into<String>,
        instructions: &[InstructionFile],
        skills: &SkillDiscovery,
    ) -> Self {
        Self::try_new(model, instructions, skills)
            .expect("bundled prompt templates must render successfully")
    }

    pub fn try_new(
        model: impl Into<String>,
        instructions: &[InstructionFile],
        skills: &SkillDiscovery,
    ) -> anyhow::Result<Self> {
        Self::new_with_prompt_dir(model, None, instructions, skills)
    }

    pub fn new_with_prompt_dir(
        model: impl Into<String>,
        prompt_dir: Option<&Path>,
        instructions: &[InstructionFile],
        skills: &SkillDiscovery,
    ) -> anyhow::Result<Self> {
        Self::new_with_prompt_dir_and_subagents(
            model,
            prompt_dir,
            instructions,
            skills,
            None,
            false,
        )
    }
}
