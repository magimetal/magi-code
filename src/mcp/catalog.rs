use super::{
    McpError, McpResult, QualifiedMcpToolName, Tool,
    protocol::{ListToolsResult, TaskSupport},
    schema_check::{CheckedSchema, SchemaBudget, SchemaIssue, compile_schema},
};
use crate::cancellation::AgentCancellation;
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
        cancellation: Option<&AgentCancellation>,
    ) -> McpResult<ToolCatalog> {
        ToolCatalog::from_list(server, self.tools, tasks, legacy_schema, cancellation)
    }
}

pub(crate) const TASK_REQUIRED: &str =
    "requires MCP tasks; magi-code does not support task execution";

#[derive(Clone, Debug, Default)]
pub(crate) struct ToolCatalog {
    pub(crate) tools: BTreeMap<QualifiedMcpToolName, Tool>,
    pub(crate) legacy_structured_content: bool,
    pub(super) output_checks: BTreeMap<QualifiedMcpToolName, OutputCheck>,
    pub(crate) unavailable: BTreeMap<QualifiedMcpToolName, &'static str>,
    notices: Vec<String>,
    omissions: Vec<String>,
    remaining_notices: usize,
}

#[derive(Debug, Clone)]
pub(super) enum OutputCheck {
    Checked(Arc<CheckedSchema>),
    Unchecked,
}

impl ToolCatalog {
    pub(crate) fn from_list(
        server: &str,
        entries: Vec<Value>,
        tasks_tools_call: bool,
        legacy_implicit_schema: bool,
        cancellation: Option<&AgentCancellation>,
    ) -> McpResult<Self> {
        let mut catalog = Self {
            legacy_structured_content: legacy_implicit_schema,
            ..Self::default()
        };
        let mut seen = HashSet::new();
        let mut budget = SchemaBudget::default();
        for entry in entries {
            if let Some(cancellation) = cancellation {
                cancellation.check().map_err(McpError::transport)?;
            }
            let Some(name) = entry.get("name").and_then(Value::as_str) else {
                catalog
                    .omissions
                    .push("omitted tool with missing or invalid name".to_string());
                continue;
            };
            let Ok(key) = QualifiedMcpToolName::new(server, name) else {
                catalog
                    .omissions
                    .push("omitted tool with unusable name".to_string());
                continue;
            };
            if !seen.insert(key.clone()) {
                catalog.tools.remove(&key);
                catalog.output_checks.remove(&key);
                catalog.reject(key, "duplicate tool name or alias");
                continue;
            }
            if !legacy_implicit_schema && entry.get("inputSchema").is_none() {
                catalog.reject(key, "missing tool inputSchema");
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
            if let Err(issue) = compile_schema(&tool.input_schema, &mut budget) {
                match keep_unchecked(issue, &tool.input_schema, legacy_implicit_schema) {
                    Ok(reason) => catalog.notice(format!(
                        "{}: input schema not checked ({reason})",
                        key.tool()
                    )),
                    Err(reason) => {
                        catalog.reject(key, reason);
                        continue;
                    }
                }
            }
            if let Some(schema) = &tool.output_schema {
                let check = match compile_schema(schema, &mut budget) {
                    Ok(validator) => OutputCheck::Checked(Arc::new(validator)),
                    Err(issue) => match keep_unchecked(issue, schema, legacy_implicit_schema) {
                        Ok(reason) => {
                            catalog.notice(format!(
                                "{}: output schema not checked ({reason})",
                                key.tool()
                            ));
                            OutputCheck::Unchecked
                        }
                        Err(reason) => {
                            catalog.reject(key, reason);
                            continue;
                        }
                    },
                };
                catalog.output_checks.insert(key.clone(), check);
            }
            catalog.tools.insert(key, tool);
        }
        if catalog.remaining_notices != 0 {
            catalog
                .notices
                .push(format!("{} more tool notices", catalog.remaining_notices));
        }
        if let Some(cancellation) = cancellation {
            cancellation.check().map_err(McpError::transport)?;
        }
        Ok(catalog)
    }

    pub(crate) fn diagnostics(&self) -> impl Iterator<Item = &str> {
        self.omissions
            .iter()
            .chain(&self.notices)
            .map(String::as_str)
    }

    fn reject(&mut self, key: QualifiedMcpToolName, reason: &'static str) {
        self.omissions.push(format!("{}: {reason}", key.tool()));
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

fn keep_unchecked(
    issue: SchemaIssue,
    schema: &Value,
    legacy: bool,
) -> Result<&'static str, &'static str> {
    match issue {
        SchemaIssue::NotChecked(reason) => Ok(reason),
        SchemaIssue::Invalid(reason) if legacy && schema.get("$schema").is_none() => Ok(reason),
        SchemaIssue::Invalid(reason) => Err(reason),
    }
}
