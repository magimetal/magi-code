use crate::{
    cancellation::AgentCancellation,
    tools::{ToolResult, ToolResultDisplay},
    typesafe::{JevQuestion, TypeSafeClient},
};
use serde::Deserialize;
use serde_json::json;

pub(crate) const MAX_STATE_BYTES: usize = 64 * 1024;
pub(crate) const MAX_INSTRUCTIONS_BYTES: usize = 4 * 1024;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct JevArgs {
    state: serde_json::Value,
    question: JevQuestion,
}

impl JevArgs {
    pub(crate) fn validate(&self) -> anyhow::Result<()> {
        anyhow::ensure!(
            matches!(
                self.state,
                serde_json::Value::String(_)
                    | serde_json::Value::Object(_)
                    | serde_json::Value::Array(_)
            ),
            "state must be text, an object, or an array"
        );
        anyhow::ensure!(
            !self
                .state
                .as_str()
                .is_some_and(|text| text.trim().is_empty()),
            "state must not be empty"
        );
        anyhow::ensure!(
            serde_json::to_vec(&self.state)?.len() <= MAX_STATE_BYTES,
            "state exceeds {MAX_STATE_BYTES} bytes"
        );
        self.question.validate()
    }
}

pub(crate) fn run(
    client: &TypeSafeClient,
    args: JevArgs,
    cancellation: &AgentCancellation,
) -> anyhow::Result<ToolResult> {
    args.validate()?;
    cancellation.check()?;
    let result = client.ask(&args.state, &args.question)?;
    cancellation.check()?;
    Ok(ToolResult {
        tool_name: "jev".to_string(),
        success: true,
        content: serde_json::to_string_pretty(&result.value)?,
        metadata: json!({"cached": result.cached, "model": result.model, "question_type": args.question.kind()}),
        display: ToolResultDisplay::default(),
    })
}
