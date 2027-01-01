use super::{
    McpError, McpResult, QualifiedMcpToolName, Tool,
    protocol::{ListToolsResult, TaskSupport},
    tool_schema::compile_schema,
};
use jsonschema::Validator;
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashSet},
    sync::Arc,
};

const MAX_NOTICES: usize = 8;
const MAX_TOOLS_LIST_PAGES: usize = 100;

#[derive(Default)]
pub(super) struct ToolPages {
    tools: Vec<Value>,
    cursors: HashSet<String>,
}

impl ToolPages {
    pub(super) fn add(&mut self, value: Value) -> McpResult<Option<String>> {
        let page: ListToolsResult = serde_json::from_value(value).map_err(McpError::transport)?;
        self.tools.extend(page.tools);
        if let Some(cursor) = &page.next_cursor {
            if !self.cursors.insert(cursor.clone()) {
                return Err(McpError::Transport(
                    "MCP tools/list returned repeated pagination cursor".to_owned(),
                ));
            }
            if self.cursors.len() >= MAX_TOOLS_LIST_PAGES {
                return Err(McpError::Transport(
                    "MCP tools/list exceeded page limit".to_owned(),
                ));
            }
        }
        Ok(page.next_cursor)
    }

    pub(super) fn into_catalog(
        self,
        server: &str,
        tasks: bool,
        legacy_schema: bool,
    ) -> ToolCatalog {
        ToolCatalog::from_list(server, self.tools, tasks, legacy_schema)
    }
}

pub(crate) const TASK_REQUIRED: &str =
    "requires MCP tasks; magi-code does not support task execution";

#[derive(Clone, Debug, Default)]
pub(crate) struct ToolCatalog {
    pub(crate) tools: BTreeMap<QualifiedMcpToolName, Tool>,
    pub(crate) output_validators: BTreeMap<QualifiedMcpToolName, Arc<Validator>>,
    pub(crate) unavailable: BTreeMap<QualifiedMcpToolName, &'static str>,
    pub(crate) notices: Vec<String>,
    remaining_notices: usize,
}

impl ToolCatalog {
    pub(crate) fn from_list(
        server: &str,
        entries: Vec<Value>,
        tasks_tools_call: bool,
        legacy_implicit_schema: bool,
    ) -> Self {
        let mut catalog = Self::default();
        let mut seen = HashSet::new();
        for entry in entries {
            let Some(name) = entry.get("name").and_then(Value::as_str) else {
                catalog.notice("omitted tool with missing or invalid name".to_string());
                continue;
            };
            let Ok(key) = QualifiedMcpToolName::new(server, name) else {
                catalog.notice("omitted tool with unusable name".to_string());
                continue;
            };
            if !seen.insert(key.clone()) {
                catalog.tools.remove(&key);
                catalog.output_validators.remove(&key);
                catalog.reject(key, "duplicate tool name or alias");
                continue;
            }
            let Ok(tool) = serde_json::from_value::<Tool>(entry) else {
                catalog.reject(key, "invalid tool descriptor");
                continue;
            };
            let task_support = tool
                .execution
                .as_ref()
                .and_then(|execution| execution.task_support);
            match (tasks_tools_call, task_support) {
                (true, Some(TaskSupport::Required)) => {
                    catalog.reject(key, TASK_REQUIRED);
                    continue;
                }
                (true, Some(TaskSupport::Unknown)) => {
                    catalog.reject(key, "unrecognized MCP task support");
                    continue;
                }
                (false, Some(TaskSupport::Required)) => catalog.notice(format!(
                    "{}: ignored task requirement without the server task capability",
                    key.tool()
                )),
                _ => {}
            }
            if let Err(reason) = compile_schema(&tool.input_schema) {
                if !legacy_implicit_schema || tool.input_schema.get("$schema").is_some() {
                    catalog.reject(key, reason);
                    continue;
                }
                catalog.notice(format!(
                    "{}: using legacy input schema ({reason})",
                    key.tool()
                ));
            }
            if let Some(schema) = &tool.output_schema {
                match compile_schema(schema) {
                    Ok(validator) => {
                        catalog
                            .output_validators
                            .insert(key.clone(), Arc::new(validator));
                    }
                    Err(reason) if legacy_implicit_schema && schema.get("$schema").is_none() => {
                        catalog.notice(format!(
                            "{}: using legacy output schema ({reason})",
                            key.tool()
                        ));
                    }
                    Err(reason) => {
                        catalog.reject(key, reason);
                        continue;
                    }
                }
            }
            catalog.tools.insert(key, tool);
        }
        if catalog.remaining_notices != 0 {
            catalog
                .notices
                .push(format!("{} more tool notices", catalog.remaining_notices));
        }
        catalog
    }

    fn reject(&mut self, key: QualifiedMcpToolName, reason: &'static str) {
        self.notice(format!("{}: {reason}", key.tool()));
        self.unavailable.insert(key, reason);
    }

    fn notice(&mut self, notice: String) {
        if self.notices.len() < MAX_NOTICES {
            self.notices.push(notice);
        } else {
            self.remaining_notices += 1;
        }
    }
}
