pub use crate::output::{ToolResult, ToolResultDisplay};
use crate::tool_contract::{metadata_key as meta, tool_name};
use serde_json::Value;
use std::borrow::Cow;

impl ToolResult {
    pub(crate) fn structured_content(&self) -> Option<Cow<'_, Value>> {
        match self.tool_name.as_str() {
            "read" => self.metadata.get("structured_result").map(Cow::Borrowed),
            name if name.starts_with("mcp__") || name.starts_with(super::client::PREFIX) => {
                self.metadata.get("structured_result").map(Cow::Borrowed)
            }
            tool_name::BASH => self.foreground_bash_content().map(Cow::Owned),
            // Content is the JSON document; parsed on demand to keep session metadata small.
            tool_name::SESSION_HISTORY if self.success => {
                serde_json::from_str(&self.content).ok().map(Cow::Owned)
            }
            _ => None,
        }
    }

    /// Separate streams and exit status so Code Mode scripts need not parse text.
    /// Built on demand to keep session metadata free of duplicate output.
    fn foreground_bash_content(&self) -> Option<Value> {
        let metadata = &self.metadata;
        if metadata.get("job_id").is_some() || !metadata[meta::STDOUT].is_string() {
            return None;
        }
        Some(serde_json::json!({
            "text": self.content,
            (meta::STDOUT): metadata[meta::STDOUT],
            (meta::STDERR): metadata[meta::STDERR],
            (meta::EXIT_CODE): metadata[meta::EXIT_CODE],
            (meta::TIMED_OUT): metadata[meta::TIMED_OUT],
            (meta::STDOUT_TRUNCATED): metadata[meta::STDOUT_TRUNCATED],
            (meta::STDERR_TRUNCATED): metadata[meta::STDERR_TRUNCATED],
        }))
    }

    pub(crate) fn structured_result(&self, provider_output: &str) -> Value {
        let content = self
            .structured_content()
            .map(Cow::into_owned)
            .unwrap_or_else(|| serde_json::json!({"text":provider_output}));
        if self.success {
            serde_json::json!({"success":true,"content":content})
        } else {
            serde_json::json!({"success":false,"content":content,"error":{"code":"tool_error","message":provider_output}})
        }
    }
}
