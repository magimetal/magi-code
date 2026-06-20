use super::{
    ToolCapability, ToolResult, ToolResultDisplay, ToolRuntime,
    args::{
        BrowserArgs, CodeSearchArgs, FffindArgs, FfgrepArgs, ParallelSubagentsArgs, ReadArgs,
        SkillArgs, ViewImageArgs, WebSearchArgs,
    },
};
use crate::output::ToolDispatchContext;
use serde_json::{Value, json};

impl ToolRuntime {
    // Convenience wrapper for callers that do not have session/activity output context.
    // Production prompt expansion and tests both route here; contextual tool activity uses
    // `dispatch_with_context`.
    pub fn dispatch(&self, name: &str, arguments: Value) -> ToolResult {
        self.dispatch_with_context(name, arguments, ToolDispatchContext::new(None, None))
    }

    pub(crate) fn dispatch_with_context(
        &self,
        name: &str,
        arguments: Value,
        context: ToolDispatchContext,
    ) -> ToolResult {
        match self.dispatch_inner(name, arguments, context) {
            Ok(result) => result,
            Err(error) => ToolResult {
                tool_name: name.to_string(),
                success: false,
                content: error.to_string(),
                metadata: json!({}),
                display: ToolResultDisplay::default(),
            },
        }
    }

    fn dispatch_inner(
        &self,
        name: &str,
        arguments: Value,
        context: ToolDispatchContext,
    ) -> anyhow::Result<ToolResult> {
        context.cancellation.check()?;
        let tool = ToolCapability::from_dispatch_name(name)
            .ok_or_else(|| anyhow::anyhow!("unknown tool '{name}'"))?;
        match tool {
            ToolCapability::Read => {
                self.read(serde_json::from_value::<ReadArgs>(arguments)?.validate()?)
            }
            ToolCapability::ViewImage => self.view_image(
                serde_json::from_value::<ViewImageArgs>(arguments)?.validate()?,
                &context.cancellation,
            ),
            ToolCapability::Bash => {
                self.bash(serde_json::from_value(arguments)?, &context.cancellation)
            }
            ToolCapability::Browser => self.browser(
                serde_json::from_value::<BrowserArgs>(arguments)?.validate()?,
                &context.cancellation,
            ),
            ToolCapability::Edit => self.edit(serde_json::from_value(arguments)?),
            ToolCapability::Write => self.write_file(serde_json::from_value(arguments)?),
            ToolCapability::Ffgrep => self.ffgrep(
                serde_json::from_value::<FfgrepArgs>(arguments)?.validate()?,
                &context.cancellation,
            ),
            ToolCapability::Fffind => {
                self.fffind(serde_json::from_value::<FffindArgs>(arguments)?.validate()?)
            }
            ToolCapability::Skill => {
                self.skill(serde_json::from_value::<SkillArgs>(arguments)?.validate()?)
            }
            ToolCapability::ParallelSubagents => {
                let tool_args: ParallelSubagentsArgs = serde_json::from_value(arguments)?;
                let runtime_args = crate::subagents::ParallelSubagentsArgs::try_from(tool_args)?;
                let arguments = serde_json::to_value(runtime_args)?;
                self.parallel_subagents
                    .as_ref()
                    .map(|runner| runner(arguments, context))
                    .ok_or_else(|| anyhow::anyhow!("parallel_subagents runtime is not configured"))
            }
            ToolCapability::WebSearch => {
                self.web_search(serde_json::from_value::<WebSearchArgs>(arguments)?.validate()?)
            }
            ToolCapability::CodeSearch => {
                self.code_search(serde_json::from_value::<CodeSearchArgs>(arguments)?.validate()?)
            }
        }
    }
}
