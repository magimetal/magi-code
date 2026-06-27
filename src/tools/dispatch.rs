use super::{
    ToolCapability, ToolResult, ToolResultDisplay, ToolRuntime,
    args::{
        AstGrepArgs, BrowserArgs, CodeSearchArgs, FindArgs, GrepArgs, ListFilesArgs,
        ParallelSubagentsArgs, ReadArgs, SkillArgs, ViewImageArgs, WebFetchArgs, WebSearchArgs,
    },
};
use crate::{mcp::ContentBlock, output::ToolDispatchContext};
use serde_json::{Value, json};

pub(crate) const MAX_MCP_TOOL_TEXT_BYTES: usize = 65_536;
pub(crate) const MAX_MCP_STRUCTURED_JSON_BYTES: usize = 16_384;
const MCP_TOOL_PREFIX: &str = "mcp__";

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
        if name.starts_with(MCP_TOOL_PREFIX) {
            if self.is_tool_disabled(name) {
                anyhow::bail!("tool disabled for this session: {name}");
            }
            return self.dispatch_mcp(name, arguments, &context);
        }
        let tool = ToolCapability::from_dispatch_name(name)
            .ok_or_else(|| anyhow::anyhow!("unknown tool '{name}'"))?;
        if self.is_tool_disabled(tool.canonical_name()) {
            anyhow::bail!("tool disabled for this session: {name}");
        }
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
            ToolCapability::Grep => self.grep(
                serde_json::from_value::<GrepArgs>(arguments)?.validate()?,
                &context.cancellation,
            ),
            ToolCapability::Find => {
                self.find(serde_json::from_value::<FindArgs>(arguments)?.validate()?)
            }
            ToolCapability::ListFiles => {
                self.list_files(serde_json::from_value::<ListFilesArgs>(arguments)?.validate()?)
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
            ToolCapability::WebFetch => self.web_fetch(
                serde_json::from_value::<WebFetchArgs>(arguments)?.validate()?,
                &context.cancellation,
            ),
            ToolCapability::WebSearch => self.web_search(
                serde_json::from_value::<WebSearchArgs>(arguments)?.validate()?,
                &context.cancellation,
            ),
            ToolCapability::CodeSearch => self.code_search(
                serde_json::from_value::<CodeSearchArgs>(arguments)?.validate()?,
                &context.cancellation,
            ),
            ToolCapability::AstGrep => self.ast_grep(
                serde_json::from_value::<AstGrepArgs>(arguments)?.validate()?,
                &context.cancellation,
            ),
        }
    }

    fn dispatch_mcp(
        &self,
        name: &str,
        arguments: Value,
        context: &ToolDispatchContext,
    ) -> anyhow::Result<ToolResult> {
        context.cancellation.check()?;
        let manager = self
            .mcp
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("MCP tool runtime is not configured"))?
            .lock()
            .map_err(|_| anyhow::anyhow!("MCP tool runtime lock poisoned"))?;
        let result = manager.call_tool_cancellable(name, Some(arguments), &context.cancellation);
        Ok(match result {
            Ok(result) => mcp_call_result_to_tool_result(name, result),
            Err(error) => ToolResult {
                tool_name: name.to_string(),
                success: false,
                content: bounded_text(&error.to_string(), MAX_MCP_TOOL_TEXT_BYTES),
                metadata: json!({"mcp": true}),
                display: ToolResultDisplay::default(),
            },
        })
    }
}

fn mcp_call_result_to_tool_result(name: &str, result: crate::mcp::CallToolResult) -> ToolResult {
    let content = sanitize_mcp_result_content(&result);
    ToolResult {
        tool_name: name.to_string(),
        success: !result.is_error.unwrap_or(false),
        content,
        metadata: json!({"mcp": true, "is_error": result.is_error.unwrap_or(false)}),
        display: ToolResultDisplay::default(),
    }
}

fn sanitize_mcp_result_content(result: &crate::mcp::CallToolResult) -> String {
    let mut output = String::new();
    for block in &result.content {
        if !output.is_empty() {
            output.push('\n');
        }
        match block {
            ContentBlock::Text { text } => output.push_str(text),
            ContentBlock::Image { mime_type, .. } => {
                output.push_str(&format!("[mcp content block redacted: image {mime_type}]"))
            }
            ContentBlock::Audio { mime_type, .. } => {
                output.push_str(&format!("[mcp content block redacted: audio {mime_type}]"))
            }
            ContentBlock::Resource { resource } => {
                let mime = resource.mime_type.as_deref().unwrap_or("unknown");
                output.push_str(&format!("[mcp content block redacted: resource {mime}]"));
            }
        }
    }
    if let Some(structured) = &result.structured_content {
        if !output.is_empty() {
            output.push('\n');
        }
        let structured = structured.to_string();
        output.push_str("structuredContent: ");
        output.push_str(&bounded_text(&structured, MAX_MCP_STRUCTURED_JSON_BYTES));
    }
    bounded_text(&output, MAX_MCP_TOOL_TEXT_BYTES)
}

fn bounded_text(text: &str, max_bytes: usize) -> String {
    if text.len() <= max_bytes {
        return text.to_string();
    }
    let mut end = max_bytes;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    format!(
        "{}\n[truncated: MCP output exceeded {max_bytes} bytes]",
        &text[..end]
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mcp::protocol::{CallToolResult, ContentBlock};
    use std::{
        collections::HashSet,
        sync::{Arc, Mutex},
    };

    #[test]
    fn legacy_grep_and_find_dispatch_aliases_still_execute() {
        let temp = tempfile::TempDir::new().unwrap();
        std::fs::write(temp.path().join("needle.txt"), "needle\n").unwrap();
        let runtime = ToolRuntime::new(temp.path()).unwrap();

        let grep = runtime.dispatch("ffgrep", json!({"pattern":"needle", "path":"."}));
        assert!(grep.success, "{}", grep.content);
        assert_eq!(grep.tool_name, "grep");
        assert!(grep.content.contains("needle.txt"));

        let find = runtime.dispatch("fffind", json!({"query":"needle", "kind":"files"}));
        assert!(find.success, "{}", find.content);
        assert_eq!(find.tool_name, "find");
        assert!(find.content.contains("needle.txt"));
    }

    #[test]
    fn disabled_builtin_and_alias_are_rejected_before_execution() {
        let temp = tempfile::TempDir::new().unwrap();
        let disabled = Arc::new(Mutex::new(HashSet::from(["bash".to_string()])));
        let runtime = ToolRuntime::new(temp.path())
            .unwrap()
            .with_disabled_tools(disabled);

        let result = runtime.dispatch("shell", json!({"command":"printf nope"}));

        assert!(!result.success);
        assert_eq!(result.content, "tool disabled for this session: shell");
    }

    #[test]
    fn disabled_mcp_tool_is_rejected_before_mcp_runtime_lookup() {
        let temp = tempfile::TempDir::new().unwrap();
        let disabled = Arc::new(Mutex::new(HashSet::from(["mcp__mock__echo".to_string()])));
        let runtime = ToolRuntime::new(temp.path())
            .unwrap()
            .with_disabled_tools(disabled);

        let result = runtime.dispatch("mcp__mock__echo", json!({"text":"hi"}));

        assert!(!result.success);
        assert_eq!(
            result.content,
            "tool disabled for this session: mcp__mock__echo"
        );
    }

    #[test]
    fn mcp_result_sanitizer_bounds_text_and_structured_content() {
        let result = CallToolResult {
            content: vec![ContentBlock::Text {
                text: "x".repeat(MAX_MCP_TOOL_TEXT_BYTES + 100),
            }],
            structured_content: Some(
                json!({"value":"y".repeat(MAX_MCP_STRUCTURED_JSON_BYTES + 100)}),
            ),
            is_error: Some(false),
        };

        let tool_result = mcp_call_result_to_tool_result("mcp__mock__echo", result);

        assert!(tool_result.success);
        assert!(tool_result.content.len() <= MAX_MCP_TOOL_TEXT_BYTES + 64);
        assert!(
            tool_result
                .content
                .contains("[truncated: MCP output exceeded")
        );
    }

    #[test]
    fn mcp_result_sanitizer_redacts_non_text_blocks_and_preserves_error_flag() {
        let result = CallToolResult {
            content: vec![
                ContentBlock::Image {
                    data: "base64".to_string(),
                    mime_type: "image/png".to_string(),
                },
                ContentBlock::Audio {
                    data: "base64".to_string(),
                    mime_type: "audio/wav".to_string(),
                },
            ],
            structured_content: None,
            is_error: Some(true),
        };

        let tool_result = mcp_call_result_to_tool_result("mcp__mock__echo", result);

        assert!(!tool_result.success);
        assert!(tool_result.content.contains("image image/png"));
        assert!(tool_result.content.contains("audio audio/wav"));
        assert!(!tool_result.content.contains("base64"));
    }
}
