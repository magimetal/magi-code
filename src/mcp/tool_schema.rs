use crate::mcp::{QualifiedMcpToolName, protocol::Tool};
use serde_json::{Value, json};

pub(crate) fn provider_tool_definition(qualified: &QualifiedMcpToolName, tool: &Tool) -> Value {
    let name = qualified.as_str();
    let description = tool
        .description
        .as_deref()
        .or(tool.title.as_deref())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToString::to_string)
        .unwrap_or_else(|| format!("MCP tool from server {}", qualified.server()));
    let description = if qualified.is_alias() {
        format!(
            "MCP server {}, tool {}. {description}",
            qualified.server(),
            qualified.tool()
        )
    } else {
        description
    };
    json!({
        "type": "function",
        "name": name,
        "description": description,
        "parameters": crate::tools::contract::with_required_intent(json!({
            "type": "object",
            "properties": {"arguments": object_schema_or_default(&tool.input_schema, name)},
            "required": ["arguments"],
            "additionalProperties": false
        })),
    })
}
fn object_schema_or_default(schema: &Value, name: &str) -> Value {
    if schema.as_object().and_then(|object| object.get("type"))
        == Some(&Value::String("object".to_string()))
    {
        let mut schema = schema.clone();
        remove_lookaround_patterns(&mut schema);
        // Keep local references rooted in the server schema when embedding it.
        schema
            .as_object_mut()
            .expect("object schema")
            .entry("$id")
            .or_insert_with(|| json!(format!("urn:magi-code:mcp:{name}")));
        schema
    } else {
        default_schema()
    }
}

/// Provider regex engines (OpenAI) reject lookaround and fail the whole request.
/// Move such `pattern` constraints into the node description; the MCP server
/// still validates its own arguments.
fn remove_lookaround_patterns(schema: &mut Value) {
    let Some(object) = schema.as_object_mut() else {
        return;
    };
    if let Some(pattern) = object
        .get("pattern")
        .and_then(Value::as_str)
        .filter(|pattern| pattern_uses_lookaround(pattern))
        .map(ToString::to_string)
    {
        object.remove("pattern");
        let note = format!("Must match regex: {pattern}");
        let description = match object.get("description").and_then(Value::as_str) {
            Some(existing) if !existing.trim().is_empty() => format!("{existing} ({note})"),
            _ => note,
        };
        object.insert("description".to_string(), Value::String(description));
    }
    for (keyword, value) in object.iter_mut() {
        match keyword.as_str() {
            "items"
            | "additionalItems"
            | "additionalProperties"
            | "unevaluatedItems"
            | "unevaluatedProperties"
            | "not"
            | "if"
            | "then"
            | "else"
            | "contains"
            | "propertyNames"
            | "contentSchema"
            | "allOf"
            | "anyOf"
            | "oneOf"
            | "prefixItems" => remove_lookaround_patterns_in_schemas(value),
            "properties" | "patternProperties" | "$defs" | "definitions" | "dependentSchemas"
            | "dependencies" => {
                if let Some(schemas) = value.as_object_mut() {
                    schemas.values_mut().for_each(remove_lookaround_patterns);
                }
            }
            _ => {}
        }
    }
}

fn remove_lookaround_patterns_in_schemas(value: &mut Value) {
    match value {
        Value::Array(schemas) => schemas.iter_mut().for_each(remove_lookaround_patterns),
        schema => remove_lookaround_patterns(schema),
    }
}

fn pattern_uses_lookaround(pattern: &str) -> bool {
    ["(?=", "(?!", "(?<=", "(?<!"]
        .iter()
        .any(|lookaround| pattern.contains(lookaround))
}

fn default_schema() -> Value {
    json!({"type":"object","properties":{},"additionalProperties":true})
}
