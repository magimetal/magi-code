#[cfg(test)]
pub(crate) use crate::config::{
    BashToolSettings, EditToolSettings, FffindToolSettings, FfgrepToolSettings,
    ParallelSubagentsToolSettings, ReadToolSettings, WriteToolSettings,
};
pub(crate) use crate::config::{ToolOutputCompressionSettings, ToolSettings};

mod args;
mod bash;
mod browser;
mod capability;
pub(crate) mod contract;
mod descriptions;
mod dispatch;
mod exa;
mod fff;
mod fs;
mod grep;
pub(crate) mod process;
mod result;
mod runtime;
mod skill;
mod view_image;

pub use capability::ToolCapability;
#[cfg(test)]
pub(crate) use capability::mvp_tool_definitions_json;
pub(crate) use capability::{
    MVP_TOOL_CAPABILITIES, mvp_tool_definitions_json_with_parallel_subagents,
    tool_definitions_json_with_dynamic,
};
pub use result::{ToolResult, ToolResultDisplay};
pub use runtime::ToolRuntime;

#[cfg(test)]
mod tests;
