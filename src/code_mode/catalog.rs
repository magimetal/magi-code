use crate::tools::{MVP_TOOL_CAPABILITIES, ToolCapability, ToolRuntime};
use serde_json::{Value, json};

#[derive(Clone, Copy)]
pub(crate) enum ToolCatalogSurface {
    DirectProviderFull,
    DirectProviderCodeModeOnly,
    CodeModeInternal,
}

/// Code-mode Only keeps `magi_control` and `session_history` direct, plus tools this launch enabled with --enable-tool.
fn shown_in_code_mode_only(runtime: &ToolRuntime, name: &str) -> bool {
    use crate::tools::contract::tool_name::{BASH, BASH_JOB, MAGI_CONTROL, SESSION_HISTORY};
    // bash_job only manages jobs that bash starts, so it follows bash.
    let key = if name == BASH_JOB { BASH } else { name };
    matches!(name, MAGI_CONTROL | SESSION_HISTORY)
        || ToolRuntime::canonical_disabled_key(key).is_ok_and(|key| {
            runtime
                .code_mode_settings()
                .launch_enabled_direct_tools
                .contains(&key)
        })
}

/// Enabled and permitted for this runtime; inspection-only agents cannot batch tools.
pub(crate) fn code_mode_available(runtime: &ToolRuntime) -> bool {
    runtime.code_mode_settings().enabled && !runtime.is_tool_disabled(super::TOOL_NAME)
}

/// Code-mode Only hides this tool from direct provider calls; it still runs inside code_mode.
pub(crate) fn hidden_by_code_mode_only(runtime: &ToolRuntime, name: &str) -> bool {
    code_mode_available(runtime)
        && runtime.code_mode_settings().code_mode_only
        && name != super::TOOL_NAME
        && !shown_in_code_mode_only(runtime, name)
}

pub(crate) fn effective_catalog(runtime: &ToolRuntime, surface: ToolCatalogSurface) -> Vec<Value> {
    let internal_runtime;
    let runtime = if matches!(surface, ToolCatalogSurface::CodeModeInternal) {
        internal_runtime = runtime.for_code_mode();
        &internal_runtime
    } else {
        runtime
    };
    let mut definitions: Vec<_> = MVP_TOOL_CAPABILITIES
        .iter()
        .copied()
        .filter(|tool| !runtime.is_tool_disabled(tool.canonical_name()))
        .filter(|tool| *tool != ToolCapability::Subagents || runtime.subagents_schema_enabled())
        .map(ToolCapability::provider_definition_json)
        .chain(
            runtime
                .dynamic_provider_tool_definitions()
                .into_iter()
                .filter(|definition| {
                    definition["name"].as_str().is_some_and(|name| {
                        name != super::TOOL_NAME
                            && ToolCapability::from_dispatch_name(name).is_none()
                            && !runtime.is_tool_disabled(name)
                    })
                }),
        )
        .filter(|definition| match surface {
            ToolCatalogSurface::DirectProviderFull => true,
            ToolCatalogSurface::DirectProviderCodeModeOnly => definition["name"]
                .as_str()
                .is_some_and(|name| shown_in_code_mode_only(runtime, name)),
            ToolCatalogSurface::CodeModeInternal => definition["name"] != "magi_control",
        })
        .collect();
    if matches!(surface, ToolCatalogSurface::CodeModeInternal) {
        let mut schemas = runtime.dynamic_tool_output_schemas();
        for definition in &mut definitions {
            let Some(name) = definition["name"].as_str().map(str::to_owned) else {
                continue;
            };
            // Inner calls take no intent; client tools keep their declared schemas.
            if !name.starts_with(crate::tools::client::PREFIX) {
                crate::tools::contract::remove_intent(&mut definition["parameters"]);
            }
            if let Some(schema) = schemas.remove(&name) {
                definition["output_schema"] = json!({"type":"object","properties":{
                    "success":{"type":"boolean"},"content":{"type":"object","properties":{
                        "content":{"type":"array","items":{"type":"object"}},
                        "structuredContent":{"anyOf":[schema,{"type":"null"}]},
                        "complete":{"type":"boolean"}
                    }}
                },"required":["success"]});
            }
        }
    }
    if !matches!(surface, ToolCatalogSurface::CodeModeInternal) && code_mode_available(runtime) {
        definitions.push(super::definition());
    }
    definitions
}

pub(crate) struct Catalog(pub(crate) Vec<Value>);

impl Catalog {
    pub(crate) fn discover(&self, operation: &str, query: &str) -> Value {
        let canonical = ToolCapability::canonical_dispatch_name(query);
        match operation {
            "describe" => self
                .0
                .iter()
                .find(|entry| entry["name"] == canonical)
                .map(|entry| {
                    let mut entry = entry.clone();
                    entry.as_object_mut().unwrap().remove("type");
                    if let Some(tool) = ToolCapability::from_dispatch_name(query) {
                        entry["output_schema"] = tool.output_schema();
                    }
                    entry
                })
                .unwrap_or(Value::Null),
            _ => {
                let words: Vec<_> = query.split_whitespace().map(str::to_lowercase).collect();
                Value::Array(self.0.iter().filter(|entry| {
                    let text = format!("{} {}", entry["name"], entry["description"]).to_lowercase();
                    words.iter().all(|word| text.contains(word))
                }).map(|entry| json!({"name": entry["name"], "description": entry["description"]})).collect())
            }
        }
    }

    pub(crate) fn canonical_name(&self, name: &str) -> Option<String> {
        let canonical = ToolCapability::canonical_dispatch_name(name);
        self.0
            .iter()
            .any(|entry| entry["name"] == canonical)
            .then(|| canonical.to_owned())
    }
}
